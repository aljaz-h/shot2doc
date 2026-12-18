use std::{
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use ort::{
    environment::{Environment, EnvironmentBuilder},
    ep,
    session::{Session, builder::GraphOptimizationLevel},
    value::Tensor,
};

use super::{OcrConfig, OcrError, OcrModelVariant, medium_models_available};

static ORT_ENV: Mutex<Option<Environment>> = Mutex::new(None);

fn get_environment(ort_dylib_path: Option<&Path>) -> Result<Environment, OcrError> {
    let mut guard = ORT_ENV.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(env) = guard.as_ref() {
        return Ok(env.clone());
    }

    let builder = init_ort_builder(ort_dylib_path)?;
    let env = builder
        .with_name("shot2doc-ocr")
        .with_telemetry(false)
        .build()
        .map_err(|e| OcrError::Load(format!("ONNX Runtime initialization failed: {e}")))?;

    *guard = Some(env.clone());
    Ok(env)
}

fn init_ort_builder(explicit_path: Option<&Path>) -> Result<EnvironmentBuilder, OcrError> {
    let dylib_path = resolve_ort_dylib(explicit_path)?;
    ort::init_from(&dylib_path).map_err(|e| {
        OcrError::Load(format!(
            "cannot load ONNX Runtime from {}: {e}",
            dylib_path.display()
        ))
    })
}

/// Resolves `onnxruntime.dll` explicitly:
/// 1. `OcrConfig::ort_dylib_path`
/// 2. `ORT_DYLIB_PATH` environment variable
/// 3. `<exe_dir>/onnxruntime.dll`
/// Never silently falls back to `System32\onnxruntime.dll`, because Windows ships an older
/// incompatible inbox DLL there.
fn resolve_ort_dylib(explicit_path: Option<&Path>) -> Result<PathBuf, OcrError> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));

    let check_explicit = |p: &Path, source: &str| -> Result<PathBuf, OcrError> {
        if p.is_file() {
            return Ok(p.to_path_buf());
        }
        if p.is_relative() {
            if let Some(joined) = exe_dir.as_ref().map(|d| d.join(p)).filter(|j| j.is_file()) {
                return Ok(joined);
            }
        }
        Err(OcrError::Load(format!(
            "ONNX Runtime library from {source} not found: {}",
            p.display()
        )))
    };

    if let Some(p) = explicit_path {
        return check_explicit(p, "OcrConfig::ort_dylib_path");
    }
    if let Some(v) = std::env::var_os("ORT_DYLIB_PATH").filter(|v| !v.is_empty()) {
        return check_explicit(Path::new(&v), "ORT_DYLIB_PATH");
    }

    let dll_name = format!(
        "{}onnxruntime{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    );
    if let Some(p) = exe_dir.map(|d| d.join(&dll_name)).filter(|p| p.is_file()) {
        return Ok(p);
    }

    Err(OcrError::Load(format!(
        "onnxruntime library not found next to executable; pass --ort-dll or set ORT_DYLIB_PATH"
    )))
}

fn default_threads() -> usize {
    std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 6))
}

fn build_session_with_providers(
    env: &Environment,
    model_path: &Path,
    threads: usize,
    providers: Vec<ort::ep::ExecutionProviderDispatch>,
) -> Result<Session, OcrError> {
    let what = format!("loading {}", model_path.display());
    Session::builder(env)
        .map_err(|e| OcrError::Load(format!("{what}: {e}")))?
        .with_optimization_level(GraphOptimizationLevel::Level3)
        .map_err(|e| OcrError::Load(format!("{what}: {e}")))?
        .with_intra_threads(threads)
        .map_err(|e| OcrError::Load(format!("{what}: {e}")))?
        .with_inter_threads(1)
        .map_err(|e| OcrError::Load(format!("{what}: {e}")))?
        .with_parallel_execution(false)
        .map_err(|e| OcrError::Load(format!("{what}: {e}")))?
        .with_memory_pattern(false)
        .map_err(|e| OcrError::Load(format!("{what}: {e}")))?
        .with_execution_providers(providers)
        .map_err(|e| OcrError::Load(format!("{what}: {e}")))?
        .commit_from_file(model_path)
        .map_err(|e| OcrError::Load(format!("{what}: {e}")))
}

fn build_session(
    env: &Environment,
    model_path: &Path,
    threads: usize,
    use_directml: bool,
) -> Result<(Session, bool), OcrError> {
    if use_directml {
        let dml_res = build_session_with_providers(
            env,
            model_path,
            threads,
            vec![
                ep::DirectML::default().build(),
                ep::CPU::default().with_arena_allocator(false).build(),
            ],
        );
        if let Ok(sess) = dml_res {
            return Ok((sess, true));
        }
        eprintln!(
            "DirectML unavailable for {}; falling back cleanly to CPU.",
            model_path.display()
        );
    }

    let sess = build_session_with_providers(
        env,
        model_path,
        threads,
        vec![ep::CPU::default().with_arena_allocator(false).build()],
    )?;
    Ok((sess, false))
}

/// Vocabulary mapping CTC class index to character string.
/// Class `0` is CTC blank (`""`), `1..=N` are from the model `character` metadata,
/// and `N+1` is `" "` (inserted by PaddleOCR / RapidOCR).
#[derive(Debug, Clone)]
pub struct CharVocab {
    entries: Vec<String>,
}

impl CharVocab {
    pub fn from_metadata_text(raw: &str) -> Result<Self, OcrError> {
        let trimmed = raw.strip_prefix('\u{feff}').unwrap_or(raw);
        let mut entries = Vec::with_capacity(18710);
        entries.push(String::new()); // 0 = CTC blank
        for line in trimmed.lines() {
            entries.push(line.trim_end_matches('\r').to_string());
        }
        if entries.len() <= 1 {
            return Err(OcrError::Load(
                "model character metadata is empty".to_string(),
            ));
        }
        entries.push(" ".to_string()); // trailing space class
        Ok(Self { entries })
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn get(&self, idx: usize) -> &str {
        self.entries.get(idx).map(String::as_str).unwrap_or("")
    }
}

pub(crate) struct OrtSessions {
    det: Mutex<Session>,
    rec: Mutex<Session>,
    det_input_name: String,
    rec_input_name: String,
    pub(crate) vocab: CharVocab,
    pub(crate) using_directml: bool,
    pub(crate) active_variant: OcrModelVariant,
}

impl OrtSessions {
    pub fn load(config: &OcrConfig) -> Result<Self, OcrError> {
        let active_variant = if config.model_variant == OcrModelVariant::Medium
            && medium_models_available(&config.models_dir)
        {
            OcrModelVariant::Medium
        } else {
            if config.model_variant == OcrModelVariant::Medium {
                eprintln!("Medium OCR models not found in {}; falling back to Small.", config.models_dir.display());
            }
            OcrModelVariant::Small
        };
        let (det_file, rec_file) = active_variant.filenames();
        let det_path = config.models_dir.join(det_file);
        let rec_path = config.models_dir.join(rec_file);
        if !det_path.is_file() {
            return Err(OcrError::Load(format!(
                "detection model not found: {}",
                det_path.display()
            )));
        }
        if !rec_path.is_file() {
            return Err(OcrError::Load(format!(
                "recognition model not found: {}",
                rec_path.display()
            )));
        }

        let env = get_environment(config.ort_dylib_path.as_deref())?;
        let threads = config.threads.unwrap_or_else(default_threads).max(1);

        let (det, det_dml) = build_session(&env, &det_path, threads, config.use_directml)?;
        let (rec, rec_dml) = build_session(&env, &rec_path, threads, config.use_directml)?;

        let vocab = {
            let meta = rec
                .metadata()
                .map_err(|e| OcrError::Load(format!("reading rec model metadata: {e}")))?;
            let char_raw = meta.custom("character").ok_or_else(|| {
                OcrError::Load("rec model missing embedded `character` metadata".to_string())
            })?;
            CharVocab::from_metadata_text(&char_raw)?
        };

        let classes = rec
            .outputs()
            .first()
            .and_then(|o| o.dtype().tensor_shape().and_then(|s| s.last().copied()))
            .unwrap_or(-1);
        if classes > 0 && classes as usize != vocab.len() {
            return Err(OcrError::Load(format!(
                "rec model outputs {classes} classes, but vocabulary has {} entries",
                vocab.len()
            )));
        }

        let input_name = |s: &Session| {
            s.inputs()
                .first()
                .map(|i| i.name().to_string())
                .unwrap_or_else(|| "x".to_string())
        };

        Ok(Self {
            det_input_name: input_name(&det),
            rec_input_name: input_name(&rec),
            det: Mutex::new(det),
            rec: Mutex::new(rec),
            vocab,
            using_directml: det_dml && rec_dml,
            active_variant,
        })
    }

    /// Runs detection on `[1, 3, h, w]` NCHW BGR normalized floats and returns `h * w` probabilities.
    pub fn run_det(&self, data: Vec<f32>, h: usize, w: usize) -> Result<Vec<f32>, OcrError> {
        let tensor = Tensor::from_array(([1usize, 3, h, w], data.into_boxed_slice()))
            .map_err(|e| OcrError::Inference(e.to_string()))?;
        let mut session = self.det.lock().unwrap_or_else(PoisonError::into_inner);
        let outputs = session
            .run(ort::inputs![self.det_input_name.as_str() => tensor])
            .map_err(|e| OcrError::Inference(e.to_string()))?;
        let (shape, slice) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| OcrError::Inference(e.to_string()))?;
        if slice.len() != h * w {
            return Err(OcrError::Inference(format!(
                "unexpected det output shape {shape} for input {h}x{w}"
            )));
        }
        Ok(slice.to_vec())
    }

    /// Runs recognition on `[batch, 3, 48, w]` NCHW BGR normalized floats.
    /// Returns `(logits_or_probs, timesteps, num_classes)`.
    pub fn run_rec(
        &self,
        data: Vec<f32>,
        batch: usize,
        w: usize,
    ) -> Result<(Vec<f32>, usize, usize), OcrError> {
        let tensor = Tensor::from_array(([batch, 3usize, 48usize, w], data.into_boxed_slice()))
            .map_err(|e| OcrError::Inference(e.to_string()))?;
        let mut session = self.rec.lock().unwrap_or_else(PoisonError::into_inner);
        let outputs = session
            .run(ort::inputs![self.rec_input_name.as_str() => tensor])
            .map_err(|e| OcrError::Inference(e.to_string()))?;
        let (shape, slice) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| OcrError::Inference(e.to_string()))?;
        let dims: &[i64] = shape.as_ref();
        if dims.len() != 3 || dims[0] as usize != batch {
            return Err(OcrError::Inference(format!(
                "unexpected rec output shape {shape} for batch {batch}"
            )));
        }
        let timesteps = dims[1] as usize;
        let classes = dims[2] as usize;
        Ok((slice.to_vec(), timesteps, classes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vocab_inserts_blank_and_space_and_keeps_slovenian_chars() {
        let raw = "\u{feff}č\r\nš\r\nž\r\nČ\r\nŠ\r\nŽ\r\n→\r\n";
        let vocab = CharVocab::from_metadata_text(raw).unwrap();
        assert_eq!(vocab.len(), 9);
        assert_eq!(vocab.get(0), "");
        assert_eq!(vocab.get(1), "č");
        assert_eq!(vocab.get(6), "Ž");
        assert_eq!(vocab.get(7), "→");
        assert_eq!(vocab.get(8), " ");
        assert_eq!(vocab.get(99), "");
    }
}
