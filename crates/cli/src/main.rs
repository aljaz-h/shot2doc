use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    process,
};

use clap::{Parser, Subcommand, ValueEnum};
use shot2doc_core::{
    export_docx::export_to_docx,
    model::{ProjectSettings, Rect},
    ocr::{OcrConfig, OcrEngine, OcrModelVariant, OcrPageResult},
    order::natural_sort_cmp,
    pipeline::{parse_image_files, process_and_join_files},
    spell::{HunspellChecker, SpellChecker},
};

#[derive(Parser)]
#[command(name = "shot2doc-cli", version, about = "Shot2Doc offline pipeline CLI")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Copy, Clone, Debug, ValueEnum)]
enum CliModel {
    Small,
    Medium,
}

impl From<CliModel> for OcrModelVariant {
    fn from(m: CliModel) -> Self {
        match m {
            CliModel::Small => OcrModelVariant::Small,
            CliModel::Medium => OcrModelVariant::Medium,
        }
    }
}

#[derive(Subcommand)]
enum Commands {
    /// Run raw PP-OCRv6 detection and recognition on an image or directory of images
    Ocr {
        /// Input image file or directory
        input: PathBuf,
        /// Directory containing PP-OCRv6_det_small.onnx and PP-OCRv6_rec_small.onnx
        #[arg(long, default_value = "models")]
        models_dir: PathBuf,
        /// Path to onnxruntime.dll (or set ORT_DYLIB_PATH)
        #[arg(long)]
        ort_dll: Option<PathBuf>,
        /// Invert image colours before OCR (for dark-mode screenshots)
        #[arg(long)]
        invert: bool,
        /// Disable restricted Slovenian character decoding
        #[arg(long)]
        unrestricted: bool,
        /// Maximum side length before downscaling (or tile height if --tile-tall)
        #[arg(long, default_value_t = 2000)]
        max_side: u32,
        /// Enable overlapping vertical tiling for images taller than --max-side
        #[arg(long)]
        tile_tall: bool,
        /// Write JSON output to file instead of stdout
        #[arg(long, short)]
        out: Option<PathBuf>,
    },
    /// Clean, crop, detect diagrams/occlusions, and rebuild document structure (Milestone 2)
    Parse {
        /// Input image file or directory
        input: PathBuf,
        /// Directory containing PP-OCRv6_det_small.onnx and PP-OCRv6_rec_small.onnx
        #[arg(long, default_value = "models")]
        models_dir: PathBuf,
        /// Directory containing sl_SI.aff and sl_SI.dic
        #[arg(long, default_value = "dictionaries")]
        dict_dir: PathBuf,
        /// Path to onnxruntime.dll (or set ORT_DYLIB_PATH)
        #[arg(long)]
        ort_dll: Option<PathBuf>,
        /// Disable restricted Slovenian character decoding
        #[arg(long)]
        unrestricted: bool,
        /// Manual crop override as x,y,w,h in pixels (applied to same-size images)
        #[arg(long, value_parser = parse_rect)]
        crop: Option<Rect>,
        /// Write JSON output to file instead of stdout
        #[arg(long, short)]
        out: Option<PathBuf>,
    },
    /// Join overlapping screenshots, spellcheck, detect highlights, and export a Word .docx (Milestone 3)
    Export {
        /// Input directory or image files
        input: Vec<PathBuf>,
        /// Directory containing PP-OCRv6_det_small.onnx and PP-OCRv6_rec_small.onnx
        #[arg(long, default_value = "models")]
        models_dir: PathBuf,
        /// Directory containing sl_SI.aff and sl_SI.dic
        #[arg(long, default_value = "dictionaries")]
        dict_dir: PathBuf,
        /// Path to onnxruntime.dll (or set ORT_DYLIB_PATH)
        #[arg(long)]
        ort_dll: Option<PathBuf>,
        /// Disable restricted Slovenian character decoding
        #[arg(long)]
        unrestricted: bool,
        /// Keep arrow bullets (→) instead of standard Word bullets (•)
        #[arg(long)]
        keep_arrows: bool,
        /// Try optional DirectML GPU acceleration (falls back to CPU if unavailable)
        #[arg(long)]
        directml: bool,
        /// OCR model variant (small or medium; medium requires medium ONNX files)
        #[arg(long, value_enum, default_value_t = CliModel::Small)]
        model: CliModel,
        /// Keep original text colors (adjusted for white paper)
        #[arg(long)]
        keep_colors: bool,
        /// Apply suggested overlap order automatically
        #[arg(long)]
        auto_order: bool,
        /// Keep duplicate screenshots instead of skipping them
        #[arg(long)]
        keep_duplicates: bool,
        /// Preserve exact CLI file argument order instead of natural filename sort
        #[arg(long)]
        no_sort: bool,
        /// Manual crop override as x,y,w,h in pixels
        #[arg(long, value_parser = parse_rect)]
        crop: Option<Rect>,
        /// Optional JSON output path for full joined result and issues
        #[arg(long)]
        out_json: Option<PathBuf>,
        /// Output Word .docx path
        #[arg(long)]
        out_docx: PathBuf,
    },
}

fn parse_rect(s: &str) -> Result<Rect, String> {
    let parts: Vec<&str> = s.split(',').collect();
    if parts.len() != 4 {
        return Err("expected x,y,w,h".to_string());
    }
    let parse_f = |p: &str| {
        p.trim()
            .parse::<f32>()
            .map_err(|e| format!("invalid number '{p}': {e}"))
    };
    let x = parse_f(parts[0])?;
    let y = parse_f(parts[1])?;
    let width = parse_f(parts[2])?;
    let height = parse_f(parts[3])?;
    if width <= 0.0 || height <= 0.0 {
        return Err("width and height must be positive".to_string());
    }
    Ok(Rect {
        x,
        y,
        width,
        height,
    })
}

fn is_image_file(p: &Path) -> bool {
    let Some(ext) = p.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "webp"
    )
}

fn collect_inputs(input: &Path, natural_sort: bool) -> Result<Vec<PathBuf>, String> {
    if input.is_file() {
        return Ok(vec![input.to_path_buf()]);
    }
    if input.is_dir() {
        let mut files: Vec<PathBuf> = fs::read_dir(input)
            .map_err(|e| format!("reading directory {}: {e}", input.display()))?
            .filter_map(|e| e.ok().map(|ent| ent.path()))
            .filter(|p| p.is_file() && is_image_file(p))
            .collect();
        if natural_sort {
            files.sort_by(|a, b| {
                let na = a.file_name().and_then(|s| s.to_str()).unwrap_or("");
                let nb = b.file_name().and_then(|s| s.to_str()).unwrap_or("");
                natural_sort_cmp(na, nb)
            });
        } else {
            files.sort();
        }
        if files.is_empty() {
            return Err(format!("no PNG/JPEG/WebP files found in {}", input.display()));
        }
        return Ok(files);
    }
    Err(format!("input path does not exist: {}", input.display()))
}

fn load_spell(dict_dir: &Path) -> Option<HunspellChecker> {
    if dict_dir.join("sl_SI.dic").is_file() {
        match HunspellChecker::load_from_dir(dict_dir) {
            Ok(c) => Some(c),
            Err(e) => {
                eprintln!("Warning: could not load dictionary: {e}");
                None
            }
        }
    } else {
        None
    }
}

fn write_json_output(out: Option<PathBuf>, json: &str) {
    if let Some(out_path) = out {
        if let Some(parent) = out_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            let _ = fs::create_dir_all(parent);
        }
        if let Err(e) = fs::write(&out_path, json) {
            eprintln!("Error writing {}: {e}", out_path.display());
            process::exit(1);
        }
    } else {
        println!("{json}");
    }
}

fn main() {
    let cli = Cli::parse();
    match cli.command {
        Commands::Ocr {
            input,
            models_dir,
            ort_dll,
            invert,
            unrestricted,
            max_side,
            tile_tall,
            out,
        } => {
            let mut config = OcrConfig::new(models_dir);
            config.ort_dylib_path = ort_dll;
            config.det_max_side = max_side;
            config.det_tile_tall = tile_tall;
            config.restrict_charset = !unrestricted;

            let engine = match OcrEngine::load(config) {
                Ok(e) => e,
                Err(e) => {
                    eprintln!("Error: {e}");
                    process::exit(1);
                }
            };

            let files = match collect_inputs(&input, true) {
                Ok(f) => f,
                Err(e) => {
                    eprintln!("Error: {e}");
                    process::exit(1);
                }
            };

            let json = if files.len() == 1 && input.is_file() {
                match engine.recognize_file(&files[0], invert) {
                    Ok(res) => serde_json::to_string_pretty(&res).unwrap(),
                    Err(e) => {
                        eprintln!("Error: {e}");
                        process::exit(1);
                    }
                }
            } else {
                let mut results: Vec<OcrPageResult> = Vec::with_capacity(files.len());
                for f in &files {
                    match engine.recognize_file(f, invert) {
                        Ok(res) => {
                            eprintln!(
                                "{}: {} lines in {:.1} ms (det {:.1} ms, rec {:.1} ms)",
                                f.file_name().and_then(|s| s.to_str()).unwrap_or(""),
                                res.line_count,
                                res.elapsed_ms,
                                res.det_ms,
                                res.rec_ms
                            );
                            results.push(res);
                        }
                        Err(e) => {
                            eprintln!("Error on {}: {e}", f.display());
                            process::exit(1);
                        }
                    }
                }
                serde_json::to_string_pretty(&results).unwrap()
            };

            write_json_output(out, &json);
        }
        Commands::Parse {
            input,
            models_dir,
            dict_dir,
            ort_dll,
            unrestricted,
            crop,
            out,
        } => {
            let mut config = OcrConfig::new(models_dir);
            config.ort_dylib_path = ort_dll;
            config.restrict_charset = !unrestricted;

            let engine = match OcrEngine::load(config) {
                Ok(e) => e,
                Err(e) => {
                    eprintln!("Error: {e}");
                    process::exit(1);
                }
            };

            let spell = load_spell(&dict_dir);
            let spell_ref: Option<&dyn SpellChecker> =
                spell.as_ref().map(|c| c as &dyn SpellChecker);

            let files = match collect_inputs(&input, true) {
                Ok(f) => f,
                Err(e) => {
                    eprintln!("Error: {e}");
                    process::exit(1);
                }
            };
            let path_refs: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();

            match parse_image_files(&engine, &path_refs, crop, spell_ref) {
                Ok(res) => {
                    for p in &res.pages {
                        eprintln!(
                            "{}: {} blocks, {} issues, {} diagrams, dark={}, ocr={:.1} ms",
                            p.entry.id,
                            p.page.blocks.len(),
                            p.page.issues.len(),
                            p.diagram_rects.len(),
                            p.entry.dark_mode,
                            p.ocr_ms
                        );
                    }
                    let json = serde_json::to_string_pretty(&res).unwrap();
                    write_json_output(out, &json);
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    process::exit(1);
                }
            }
        }
        Commands::Export {
            input,
            models_dir,
            dict_dir,
            ort_dll,
            unrestricted,
            keep_arrows,
            directml,
            model,
            keep_colors,
            auto_order,
            keep_duplicates,
            no_sort,
            crop,
            out_json,
            out_docx,
        } => {
            let mut files = Vec::new();
            for item in &input {
                match collect_inputs(item, !no_sort) {
                    Ok(mut found) => files.append(&mut found),
                    Err(e) => {
                        eprintln!("Error: {e}");
                        process::exit(1);
                    }
                }
            }
            if files.is_empty() {
                eprintln!("Error: no input images provided");
                process::exit(1);
            }

            let mut config = OcrConfig::new(models_dir);
            config.ort_dylib_path = ort_dll;
            config.restrict_charset = !unrestricted;
            config.use_directml = directml;
            config.model_variant = model.into();

            let engine = match OcrEngine::load(config) {
                Ok(e) => {
                    eprintln!(
                        "Loaded {:?} OCR model ({})",
                        e.active_model_variant(),
                        if e.is_using_directml() { "DirectML GPU" } else { "CPU" }
                    );
                    e
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    process::exit(1);
                }
            };

            let spell = load_spell(&dict_dir);
            let spell_ref: Option<&dyn SpellChecker> =
                spell.as_ref().map(|c| c as &dyn SpellChecker);

            let settings = ProjectSettings {
                keep_original_text_colors: keep_colors,
                keep_arrow_bullets: keep_arrows,
                use_directml: directml,
                restrict_charset: !unrestricted,
                ..Default::default()
            };

            let path_refs: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
            let (out, images_map) = match process_and_join_files(
                &engine,
                &path_refs,
                crop,
                &settings,
                spell_ref,
                &HashSet::new(),
                auto_order,
                !keep_duplicates,
            ) {
                Ok(res) => res,
                Err(e) => {
                    eprintln!("Error: {e}");
                    process::exit(1);
                }
            };

            if let Err(e) = export_to_docx(&out.blocks, &images_map, &settings, &out_docx) {
                eprintln!("Error exporting docx: {e}");
                process::exit(1);
            }

            eprintln!(
                "Exported {} blocks ({} seams, {} duplicates, {} issues) to {} in {:.1} ms",
                out.blocks.len(),
                out.seams.len(),
                out.duplicates.len(),
                out.issues.len(),
                out_docx.display(),
                out.total_ms
            );

            if let Some(json_path) = out_json {
                let json = serde_json::to_string_pretty(&out).unwrap();
                write_json_output(Some(json_path), &json);
            }
        }
    }
}
