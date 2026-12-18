pub mod charset;
pub mod det;
pub mod engine;
pub mod preprocess;
pub mod rec;

use std::{
    path::{Path, PathBuf},
    time::Instant,
};

use image::RgbImage;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::model::{Line, Rect};

use self::{
    charset::AllowedCharset,
    det::detect_text_boxes,
    engine::OrtSessions,
    preprocess::invert_rgb,
    rec::recognize_boxes,
};

#[derive(Debug, Error)]
pub enum OcrError {
    #[error("failed to load OCR engine: {0}")]
    Load(String),
    #[error("failed to read image: {0}")]
    Image(String),
    #[error("OCR inference failed: {0}")]
    Inference(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OcrModelVariant {
    #[default]
    Small,
    Medium,
}

impl OcrModelVariant {
    pub fn filenames(self) -> (&'static str, &'static str) {
        match self {
            OcrModelVariant::Small => ("PP-OCRv6_det_small.onnx", "PP-OCRv6_rec_small.onnx"),
            OcrModelVariant::Medium => ("PP-OCRv6_det_medium.onnx", "PP-OCRv6_rec_medium.onnx"),
        }
    }
}

pub fn medium_models_available(models_dir: &Path) -> bool {
    let (det, rec) = OcrModelVariant::Medium.filenames();
    models_dir.join(det).is_file() && models_dir.join(rec).is_file()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrConfig {
    pub models_dir: PathBuf,
    pub ort_dylib_path: Option<PathBuf>,
    pub det_min_side: u32,
    pub det_max_side: u32,
    pub det_thresh: f32,
    pub det_box_thresh: f32,
    pub det_unclip_ratio: f32,
    pub det_use_dilation: bool,
    pub det_tile_tall: bool,
    pub rec_batch_size: usize,
    pub threads: Option<usize>,
    pub use_directml: bool,
    #[serde(default)]
    pub model_variant: OcrModelVariant,
    pub restrict_charset: bool,
    pub allowed_chars: Option<String>,
}

impl OcrConfig {
    pub fn new(models_dir: impl Into<PathBuf>) -> Self {
        Self {
            models_dir: models_dir.into(),
            ort_dylib_path: None,
            det_min_side: 736,
            det_max_side: 2000,
            det_thresh: 0.3,
            det_box_thresh: 0.5,
            det_unclip_ratio: 1.6,
            det_use_dilation: true,
            det_tile_tall: false,
            rec_batch_size: 6,
            threads: None,
            use_directml: false,
            model_variant: OcrModelVariant::Small,
            restrict_charset: true,
            allowed_chars: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrPageResult {
    pub image_path: String,
    pub width: u32,
    pub height: u32,
    pub inverted: bool,
    pub elapsed_ms: f64,
    pub det_ms: f64,
    pub rec_ms: f64,
    pub line_count: usize,
    pub lines: Vec<Line>,
}

pub struct OcrEngine {
    sessions: OrtSessions,
    config: OcrConfig,
    allowed_mask: Option<Vec<bool>>,
}

impl OcrEngine {
    pub fn load(config: OcrConfig) -> Result<Self, OcrError> {
        let sessions = OrtSessions::load(&config)?;
        let allowed_mask = if config.restrict_charset {
            let cs = match &config.allowed_chars {
                Some(custom) => AllowedCharset::from_str(custom),
                None => AllowedCharset::default_slovenian(),
            };
            Some(cs.mask_for_vocab(&sessions.vocab))
        } else {
            None
        };
        Ok(Self {
            sessions,
            config,
            allowed_mask,
        })
    }

    pub fn config(&self) -> &OcrConfig {
        &self.config
    }

    pub fn is_using_directml(&self) -> bool {
        self.sessions.using_directml
    }

    pub fn active_model_variant(&self) -> OcrModelVariant {
        self.sessions.active_variant
    }

    pub fn recognize_file(&self, path: &Path, invert: bool) -> Result<OcrPageResult, OcrError> {
        let dyn_img = image::open(path)
            .map_err(|e| OcrError::Image(format!("{}: {e}", path.display())))?;
        let rgb = dyn_img.to_rgb8();
        let image_id = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("image")
            .to_string();
        self.recognize_image(&rgb, &image_id, &path.display().to_string(), invert)
    }

    pub fn recognize_image(
        &self,
        img: &RgbImage,
        image_id: &str,
        image_path: &str,
        invert: bool,
    ) -> Result<OcrPageResult, OcrError> {
        let total_t0 = Instant::now();
        let work_img = if invert {
            std::borrow::Cow::Owned(invert_rgb(img))
        } else {
            std::borrow::Cow::Borrowed(img)
        };

        let det_t0 = Instant::now();
        let boxes = detect_text_boxes(&self.sessions, &work_img, &self.config)?;
        let det_ms = det_t0.elapsed().as_secs_f64() * 1000.0;

        let rec_t0 = Instant::now();
        let recs = recognize_boxes(
            &self.sessions,
            &work_img,
            &boxes,
            &self.config,
            self.allowed_mask.as_deref(),
        )?;
        let rec_ms = rec_t0.elapsed().as_secs_f64() * 1000.0;

        let mut lines = Vec::with_capacity(boxes.len());
        for (i, (b, r)) in boxes.into_iter().zip(recs.into_iter()).enumerate() {
            if r.text.trim().is_empty() {
                continue;
            }
            lines.push(Line {
                id: format!("{image_id}-line-{i}"),
                image_id: image_id.to_string(),
                r#box: Rect::from_quad(&b.quad),
                quad: b.quad,
                det_score: b.score,
                text: r.text,
                score: r.score,
                char_scores: r.char_scores,
                char_spans: r.char_spans,
                unrestricted_text: r.unrestricted_text,
                charset_alternatives: r.charset_alternatives,
                cut_off: false,
                behind_chrome: false,
            });
        }

        let elapsed_ms = total_t0.elapsed().as_secs_f64() * 1000.0;
        Ok(OcrPageResult {
            image_path: image_path.to_string(),
            width: img.width(),
            height: img.height(),
            inverted: invert,
            elapsed_ms,
            det_ms,
            rec_ms,
            line_count: lines.len(),
            lines,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ocr_config_defaults_to_cpu_not_directml() {
        let cfg = OcrConfig::new("models");
        assert!(!cfg.use_directml);
        assert_eq!(cfg.model_variant, OcrModelVariant::Small);
        assert!(cfg.restrict_charset);
    }

    #[test]
    fn model_variant_filenames_and_availability() {
        assert_eq!(
            OcrModelVariant::Small.filenames(),
            ("PP-OCRv6_det_small.onnx", "PP-OCRv6_rec_small.onnx")
        );
        assert_eq!(
            OcrModelVariant::Medium.filenames(),
            ("PP-OCRv6_det_medium.onnx", "PP-OCRv6_rec_medium.onnx")
        );

        let tmp = std::env::temp_dir().join("shot2doc_test_model_avail");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        assert!(!medium_models_available(&tmp));

        std::fs::write(tmp.join("PP-OCRv6_det_medium.onnx"), b"a").unwrap();
        assert!(!medium_models_available(&tmp));
        std::fs::write(tmp.join("PP-OCRv6_rec_medium.onnx"), b"b").unwrap();
        assert!(medium_models_available(&tmp));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
