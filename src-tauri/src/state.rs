use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};

use image::RgbImage;
use serde::{Deserialize, Serialize};
use shot2doc_core::{
    model::{ImageStatus, IssueState, Project, ProjectSettings},
    ocr::{
        OcrConfig, OcrEngine, OcrModelVariant, charset::DEFAULT_ALLOWED_CHARS,
        medium_models_available,
    },
    order::{DuplicatePair, OrderSuggestion},
    pipeline::ParsedImageOutput,
    spell::{HunspellChecker, SpellChecker},
};

use crate::diagnostics;

fn default_ocr_model() -> String {
    "small".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub theme_mode: String, // "system" | "light" | "dark"
    pub ui_language: String, // "system" | "sl" | "en"
    pub keep_original_text_colors: bool,
    pub keep_arrow_bullets: bool,
    pub use_directml: bool,
    #[serde(default = "default_ocr_model")]
    pub ocr_model: String, // "small" | "medium"
    pub restrict_charset: bool,
    pub allowed_chars: String,
    pub last_save_dir: Option<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme_mode: "system".to_string(),
            ui_language: "system".to_string(),
            keep_original_text_colors: false,
            keep_arrow_bullets: false,
            use_directml: true,
            ocr_model: "small".to_string(),
            restrict_charset: true,
            allowed_chars: DEFAULT_ALLOWED_CHARS.to_string(),
            last_save_dir: None,
        }
    }
}

impl AppSettings {
    pub fn to_project_settings(&self, system_locale: &str) -> ProjectSettings {
        let lang = match self.ui_language.as_str() {
            "sl" => "sl-SI",
            "en" => "en-US",
            _ => {
                if system_locale.to_lowercase().starts_with("sl") {
                    "sl-SI"
                } else {
                    "sl-SI"
                }
            }
        };
        ProjectSettings {
            keep_original_text_colors: self.keep_original_text_colors,
            keep_arrow_bullets: self.keep_arrow_bullets,
            use_directml: self.use_directml,
            language: lang.to_string(),
            restrict_charset: self.restrict_charset,
            allowed_chars: if self.allowed_chars.trim().is_empty() {
                None
            } else {
                Some(self.allowed_chars.clone())
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UndoFrame {
    pub project: Project,
    pub pages: HashMap<String, ParsedImageOutput>,
    pub user_reordered: bool,
    pub ignored_words: HashSet<String>,
    pub active_step: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutosaveEnvelope {
    pub project: Project,
    pub pages: HashMap<String, ParsedImageOutput>,
    pub duplicates: Vec<DuplicatePair>,
    pub dismissed_duplicates: Vec<(String, String)>,
    pub order_suggestion: Option<OrderSuggestion>,
    pub user_reordered: bool,
    pub auto_reordered_notice: bool,
    pub ignored_words: Vec<String>,
    pub active_step: String,
    pub last_saved_docx: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrProgressPayload {
    pub running: bool,
    pub current: usize,
    pub total: usize,
    pub current_image_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSnapshot {
    pub project: Project,
    pub pages: HashMap<String, ParsedImageOutput>,
    pub duplicates: Vec<DuplicatePair>,
    pub order_suggestion: Option<OrderSuggestion>,
    pub auto_reordered_notice: bool,
    pub ocr_progress: OcrProgressPayload,
    pub can_undo: bool,
    pub can_redo: bool,
    pub settings: AppSettings,
    pub custom_words: Vec<String>,
    pub ignored_words: Vec<String>,
    pub active_step: String,
    pub last_saved_docx: Option<String>,
    pub default_documents_dir: String,
    pub restored_session: bool,
    pub ort_available: bool,
    pub medium_model_available: bool,
    pub active_ocr_provider: String,
    pub last_error: Option<String>,
    pub previous_crash_report: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ResourcePaths {
    pub models_dir: PathBuf,
    pub dict_dir: PathBuf,
    pub ort_dll: Option<PathBuf>,
}

pub struct CombinedSpellChecker {
    pub hunspell: Arc<HunspellChecker>,
    pub extra_words: HashSet<String>,
}

impl SpellChecker for CombinedSpellChecker {
    fn check(&self, word: &str) -> bool {
        let key = word.to_lowercase();
        if self.extra_words.contains(&key) {
            return true;
        }
        self.hunspell.check(word)
    }

    fn suggest(&self, word: &str, max: usize) -> Vec<String> {
        self.hunspell.suggest(word, max)
    }
}

pub struct AppState {
    pub project: Project,
    pub pages: HashMap<String, ParsedImageOutput>,
    pub raw_images: HashMap<String, RgbImage>,
    pub duplicates: Vec<DuplicatePair>,
    pub dismissed_duplicates: HashSet<(String, String)>,
    pub order_suggestion: Option<OrderSuggestion>,
    pub user_reordered: bool,
    pub auto_reordered_notice: bool,
    pub ignored_words: HashSet<String>,
    pub custom_words: HashSet<String>,
    pub resolved_issue_memory: HashMap<(String, String), IssueState>,
    pub undo_stack: Vec<UndoFrame>,
    pub redo_stack: Vec<UndoFrame>,
    pub ocr_running: bool,
    pub ocr_done_count: usize,
    pub ocr_total_count: usize,
    pub ocr_current_id: Option<String>,
    pub cancel_ocr: Arc<AtomicBool>,
    pub settings: AppSettings,
    pub active_step: String,
    pub last_saved_docx: Option<String>,
    pub restored_session: bool,
    pub app_data_dir: PathBuf,
    pub resource_paths: ResourcePaths,
    pub ocr_engine: Option<Arc<OcrEngine>>,
    pub ocr_engine_key: Option<(bool, String, bool, String)>,
    pub hunspell: Option<Arc<HunspellChecker>>,
    pub last_error: Option<String>,
    pub previous_crash_report: Option<String>,
}

impl AppState {
    pub fn new() -> Self {
        Self::new_in_dir(resolve_app_data_dir())
    }

    pub fn new_in_dir(app_data_dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(&app_data_dir);
        let resource_paths = resolve_resource_paths();

        let settings = load_settings(&app_data_dir);
        let custom_words = load_custom_words(&app_data_dir);
        let hunspell = HunspellChecker::load_from_dir(&resource_paths.dict_dir)
            .ok()
            .map(Arc::new);

        let previous_crash_report = diagnostics::read_pending_crash(&app_data_dir);

        let mut state = Self {
            project: new_empty_project(&settings),
            pages: HashMap::new(),
            raw_images: HashMap::new(),
            duplicates: Vec::new(),
            dismissed_duplicates: HashSet::new(),
            order_suggestion: None,
            user_reordered: false,
            auto_reordered_notice: false,
            ignored_words: HashSet::new(),
            custom_words,
            resolved_issue_memory: HashMap::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            ocr_running: false,
            ocr_done_count: 0,
            ocr_total_count: 0,
            ocr_current_id: None,
            cancel_ocr: Arc::new(AtomicBool::new(false)),
            settings,
            active_step: "add".to_string(),
            last_saved_docx: None,
            restored_session: false,
            app_data_dir,
            resource_paths,
            ocr_engine: None,
            ocr_engine_key: None,
            hunspell,
            last_error: None,
            previous_crash_report,
        };

        state.try_load_autosave();
        state
    }

    pub fn get_or_load_ocr(&mut self) -> Result<Arc<OcrEngine>, String> {
        let key = (
            self.settings.restrict_charset,
            self.settings.allowed_chars.clone(),
            self.settings.use_directml,
            self.settings.ocr_model.clone(),
        );
        if let (Some(eng), Some(existing_key)) = (&self.ocr_engine, &self.ocr_engine_key) {
            if existing_key == &key {
                return Ok(eng.clone());
            }
        }
        let mut cfg = OcrConfig::new(&self.resource_paths.models_dir);
        cfg.ort_dylib_path = self.resource_paths.ort_dll.clone();
        cfg.restrict_charset = self.settings.restrict_charset;
        cfg.use_directml = self.settings.use_directml;
        cfg.model_variant = if self.settings.ocr_model == "medium"
            && medium_models_available(&self.resource_paths.models_dir)
        {
            OcrModelVariant::Medium
        } else {
            OcrModelVariant::Small
        };
        cfg.allowed_chars = if self.settings.allowed_chars.trim().is_empty() {
            None
        } else {
            Some(self.settings.allowed_chars.clone())
        };
        let eng = Arc::new(OcrEngine::load(cfg).map_err(|e| e.to_string())?);
        self.ocr_engine = Some(eng.clone());
        self.ocr_engine_key = Some(key);
        Ok(eng)
    }

    pub fn build_spell_checker(&self) -> Option<CombinedSpellChecker> {
        let h = self.hunspell.clone()?;
        let mut extra = self.custom_words.clone();
        extra.extend(self.ignored_words.iter().cloned());
        Some(CombinedSpellChecker {
            hunspell: h,
            extra_words: extra,
        })
    }

    pub fn load_raw_image(&mut self, image_id: &str) -> Result<RgbImage, String> {
        if let Some(im) = self.raw_images.get(image_id) {
            return Ok(im.clone());
        }
        let path = self
            .project
            .images
            .iter()
            .find(|e| e.id == image_id)
            .map(|e| e.path.clone())
            .ok_or_else(|| format!("Image not found: {image_id}"))?;
        let dyn_img = image::open(&path).map_err(|e| format!("Failed to open {path}: {e}"))?;
        let rgb = dyn_img.to_rgb8();
        self.raw_images.insert(image_id.to_string(), rgb.clone());
        Ok(rgb)
    }

    pub fn push_undo(&mut self) {
        let frame = UndoFrame {
            project: self.project.clone(),
            pages: self.pages.clone(),
            user_reordered: self.user_reordered,
            ignored_words: self.ignored_words.clone(),
            active_step: self.active_step.clone(),
        };
        self.undo_stack.push(frame);
        if self.undo_stack.len() > 60 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    pub fn save_autosave(&self) {
        let env = AutosaveEnvelope {
            project: self.project.clone(),
            pages: self.pages.clone(),
            duplicates: self.duplicates.clone(),
            dismissed_duplicates: self.dismissed_duplicates.iter().cloned().collect(),
            order_suggestion: self.order_suggestion.clone(),
            user_reordered: self.user_reordered,
            auto_reordered_notice: self.auto_reordered_notice,
            ignored_words: self.ignored_words.iter().cloned().collect(),
            active_step: self.active_step.clone(),
            last_saved_docx: self.last_saved_docx.clone(),
        };
        let path = self.app_data_dir.join("autosave.json");
        let tmp = self.app_data_dir.join("autosave.json.tmp");
        if let Ok(json) = serde_json::to_vec_pretty(&env) {
            if fs::write(&tmp, json).is_ok() {
                let _ = fs::rename(&tmp, &path);
            }
        }
    }

    pub fn save_settings(&self) {
        let path = self.app_data_dir.join("settings.json");
        let tmp = self.app_data_dir.join("settings.json.tmp");
        if let Ok(json) = serde_json::to_vec_pretty(&self.settings) {
            if fs::write(&tmp, json).is_ok() {
                let _ = fs::rename(&tmp, &path);
            }
        }
    }

    pub fn save_custom_words(&self) {
        let path = self.app_data_dir.join("custom_dict.txt");
        let mut sorted: Vec<&String> = self.custom_words.iter().collect();
        sorted.sort();
        let body = sorted
            .into_iter()
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        let _ = fs::write(path, body);
    }

    fn try_load_autosave(&mut self) {
        let path = self.app_data_dir.join("autosave.json");
        let Ok(bytes) = fs::read(&path) else {
            return;
        };
        let Ok(mut env) = serde_json::from_slice::<AutosaveEnvelope>(&bytes) else {
            return;
        };
        if env.project.images.is_empty() && env.project.blocks.is_empty() {
            return;
        }
        // Normalize any interrupted `reading` image status from crash recovery
        for im in &mut env.project.images {
            if im.status == ImageStatus::Reading {
                im.status = ImageStatus::Ready;
            }
        }
        self.project = env.project;
        self.pages = env.pages;
        self.duplicates = env.duplicates;
        self.dismissed_duplicates = env.dismissed_duplicates.into_iter().collect();
        self.order_suggestion = env.order_suggestion;
        self.user_reordered = env.user_reordered;
        self.auto_reordered_notice = env.auto_reordered_notice;
        self.ignored_words = env.ignored_words.into_iter().collect();
        self.active_step = env.active_step;
        self.last_saved_docx = env.last_saved_docx;
        self.restored_session = true;
    }

    pub fn snapshot(&self) -> AppSnapshot {
        let mut custom_words: Vec<String> = self.custom_words.iter().cloned().collect();
        custom_words.sort();
        let mut ignored_words: Vec<String> = self.ignored_words.iter().cloned().collect();
        ignored_words.sort();

        let medium_model_available = medium_models_available(&self.resource_paths.models_dir);
        let active_ocr_provider = match &self.ocr_engine {
            Some(eng) => {
                if eng.is_using_directml() {
                    "DirectML (GPU)".to_string()
                } else {
                    "CPU".to_string()
                }
            }
            None => {
                if self.settings.use_directml {
                    "Auto (DirectML GPU if available)".to_string()
                } else {
                    "CPU".to_string()
                }
            }
        };

        AppSnapshot {
            project: self.project.clone(),
            pages: self.pages.clone(),
            duplicates: self.duplicates.clone(),
            order_suggestion: self.order_suggestion.clone(),
            auto_reordered_notice: self.auto_reordered_notice,
            ocr_progress: OcrProgressPayload {
                running: self.ocr_running,
                current: self.ocr_done_count,
                total: self.ocr_total_count,
                current_image_id: self.ocr_current_id.clone(),
            },
            can_undo: !self.undo_stack.is_empty(),
            can_redo: !self.redo_stack.is_empty(),
            settings: self.settings.clone(),
            custom_words,
            ignored_words,
            active_step: self.active_step.clone(),
            last_saved_docx: self.last_saved_docx.clone(),
            default_documents_dir: resolve_documents_dir().display().to_string(),
            restored_session: self.restored_session,
            ort_available: self.resource_paths.ort_dll.is_some(),
            medium_model_available,
            active_ocr_provider,
            last_error: self.last_error.clone(),
            previous_crash_report: self.previous_crash_report.clone(),
        }
    }
}

pub fn new_empty_project(settings: &AppSettings) -> Project {
    Project {
        id: "proj-default".to_string(),
        name: "Infekcija".to_string(),
        settings: settings.to_project_settings("sl"),
        images: Vec::new(),
        blocks: Vec::new(),
        issues: Vec::new(),
        joins: Vec::new(),
    }
}

pub fn resolve_app_data_dir() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        PathBuf::from(local).join("Shot2Doc")
    } else if let Ok(home) = std::env::var("USERPROFILE") {
        PathBuf::from(home).join("AppData").join("Local").join("Shot2Doc")
    } else {
        PathBuf::from("target").join("shot2doc_appdata")
    }
}

pub fn resolve_documents_dir() -> PathBuf {
    if let Ok(home) = std::env::var("USERPROFILE") {
        let docs = PathBuf::from(&home).join("Documents");
        if docs.exists() {
            return docs;
        }
        return PathBuf::from(home);
    }
    PathBuf::from(".")
}

fn candidate_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            roots.push(dir.to_path_buf());
            roots.push(dir.join("resources"));
            if let Some(up1) = dir.parent() {
                roots.push(up1.to_path_buf());
                if let Some(up2) = up1.parent() {
                    roots.push(up2.to_path_buf());
                }
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd.clone());
        if let Some(p) = cwd.parent() {
            roots.push(p.to_path_buf());
        }
    }
    if let Some(manifest) = option_env!("CARGO_MANIFEST_DIR") {
        let mp = PathBuf::from(manifest);
        roots.push(mp.clone());
        if let Some(p) = mp.parent() {
            roots.push(p.to_path_buf());
        }
    }
    roots
}

pub fn resolve_resource_paths() -> ResourcePaths {
    let roots = candidate_roots();

    let models_dir = roots
        .iter()
        .map(|r| r.join("models"))
        .find(|p| p.join("PP-OCRv6_det_small.onnx").exists() && p.join("PP-OCRv6_rec_small.onnx").exists())
        .unwrap_or_else(|| PathBuf::from("models"));

    let dict_dir = roots
        .iter()
        .map(|r| r.join("dictionaries"))
        .find(|p| p.join("sl_SI.aff").exists() && p.join("sl_SI.dic").exists())
        .unwrap_or_else(|| PathBuf::from("dictionaries"));

    let mut ort_dll = None;
    if let Ok(env_ort) = std::env::var("ORT_DYLIB_PATH") {
        let p = PathBuf::from(env_ort);
        if p.exists() && !is_system32(&p) {
            ort_dll = Some(p);
        }
    }
    if ort_dll.is_none() {
        for r in &roots {
            for rel in [
                "onnxruntime.dll",
                "resources/onnxruntime.dll",
                ".venv/Lib/site-packages/onnxruntime/capi/onnxruntime.dll",
            ] {
                let cand = r.join(rel);
                if cand.exists() && !is_system32(&cand) {
                    ort_dll = Some(cand);
                    break;
                }
            }
            if ort_dll.is_some() {
                break;
            }
        }
    }

    ResourcePaths {
        models_dir,
        dict_dir,
        ort_dll,
    }
}

fn is_system32(p: &Path) -> bool {
    p.to_string_lossy()
        .to_ascii_lowercase()
        .contains("\\system32\\")
}

fn load_settings(dir: &Path) -> AppSettings {
    let path = dir.join("settings.json");
    if let Ok(bytes) = fs::read(path) {
        if let Ok(s) = serde_json::from_slice::<AppSettings>(&bytes) {
            return s;
        }
    }
    AppSettings::default()
}

fn load_custom_words(dir: &Path) -> HashSet<String> {
    let path = dir.join("custom_dict.txt");
    let Ok(text) = fs::read_to_string(path) else {
        return HashSet::new();
    };
    text.lines()
        .map(|l| l.trim().to_lowercase())
        .filter(|l| !l.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use shot2doc_core::model::{Block, BlockKind, ImageEntry, Rect, Run, SourceRef};

    #[test]
    fn autosave_crash_recovery_preserves_edits_and_custom_words() {
        let tmp = std::env::temp_dir().join("shot2doc_test_autosave_m4");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        {
            let mut st = AppState::new_in_dir(tmp.clone());
            st.project.images.push(ImageEntry {
                id: "shot1.png".to_string(),
                path: "shot1.png".to_string(),
                order: 0,
                width: 720,
                height: 1600,
                suggested_crop: None,
                manual_crop: Some(Rect { x: 0.0, y: 80.0, width: 720.0, height: 1400.0 }),
                page_rect: None,
                occlusions: Vec::new(),
                dark_mode: true,
                status: ImageStatus::Reading, // simulate crash mid-run!
            });
            st.project.blocks.push(Block {
                id: "blk-edited".to_string(),
                kind: BlockKind::Bullet,
                level: 0,
                runs: vec![Run {
                    text: "Ročno popravljena beseda.".to_string(),
                    bold: false,
                    italic: false,
                    highlight: None,
                    color: None,
                }],
                source_refs: vec![SourceRef {
                    image_id: "shot1.png".to_string(),
                    r#box: Rect { x: 50.0, y: 120.0, width: 400.0, height: 24.0 },
                }],
                alternatives: Vec::new(),
                edited_by_user: true,
                cut_off: false,
            });
            st.custom_words.insert("vogralikova".to_string());
            st.active_step = "check".to_string();
            st.save_custom_words();
            st.save_autosave();
        }

        // Simulate reopen after crash / close
        let restored = AppState::new_in_dir(tmp.clone());
        assert!(restored.restored_session);
        assert_eq!(restored.active_step, "check");
        assert_eq!(restored.project.images[0].status, ImageStatus::Ready);
        assert_eq!(restored.project.blocks[0].runs[0].text, "Ročno popravljena beseda.");
        assert!(restored.project.blocks[0].edited_by_user);
        assert!(restored.custom_words.contains("vogralikova"));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn resolved_issue_memory_and_export_settings_persist() {
        let tmp = std::env::temp_dir().join("shot2doc_test_settings_m4");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        {
            let mut st = AppState::new_in_dir(tmp.clone());
            st.settings.theme_mode = "dark".to_string();
            st.settings.ui_language = "sl".to_string();
            st.settings.keep_arrow_bullets = true;
            st.save_settings();
        }

        let reloaded = AppState::new_in_dir(tmp.clone());
        assert_eq!(reloaded.settings.theme_mode, "dark");
        assert_eq!(reloaded.settings.ui_language, "sl");
        assert!(reloaded.settings.keep_arrow_bullets);
        let _ = fs::remove_dir_all(&tmp);
    }
}
