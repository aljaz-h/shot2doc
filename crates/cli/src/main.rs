use std::{
    fs,
    path::{Path, PathBuf},
    process,
};

use clap::{Parser, Subcommand};
use shot2doc_core::{
    model::Rect,
    ocr::{OcrConfig, OcrEngine, OcrPageResult},
    pipeline::parse_image_files,
    spell::{HunspellChecker, SpellChecker},
};

#[derive(Parser)]
#[command(name = "shot2doc-cli", version, about = "Shot2Doc offline pipeline CLI")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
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

fn collect_inputs(input: &Path) -> Result<Vec<PathBuf>, String> {
    if input.is_file() {
        return Ok(vec![input.to_path_buf()]);
    }
    if input.is_dir() {
        let mut files: Vec<PathBuf> = fs::read_dir(input)
            .map_err(|e| format!("reading directory {}: {e}", input.display()))?
            .filter_map(|e| e.ok().map(|ent| ent.path()))
            .filter(|p| p.is_file() && is_image_file(p))
            .collect();
        files.sort();
        if files.is_empty() {
            return Err(format!("no PNG/JPEG/WebP files found in {}", input.display()));
        }
        return Ok(files);
    }
    Err(format!("input path does not exist: {}", input.display()))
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

            let files = match collect_inputs(&input) {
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

            let spell: Option<HunspellChecker> = if dict_dir.join("sl_SI.dic").is_file() {
                match HunspellChecker::load_from_dir(&dict_dir) {
                    Ok(c) => Some(c),
                    Err(e) => {
                        eprintln!("Warning: could not load dictionary: {e}");
                        None
                    }
                }
            } else {
                None
            };
            let spell_ref: Option<&dyn SpellChecker> =
                spell.as_ref().map(|c| c as &dyn SpellChecker);

            let files = match collect_inputs(&input) {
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
    }
}
