use std::{
    backtrace::Backtrace,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::state::AppState;

const MAX_LOG_BYTES: u64 = 512 * 1024;

pub fn logs_dir(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("logs")
}

pub fn log_file_path(app_data_dir: &Path) -> PathBuf {
    logs_dir(app_data_dir).join("shot2doc.log")
}

pub fn pending_crash_path(app_data_dir: &Path) -> PathBuf {
    logs_dir(app_data_dir).join("last-crash.txt")
}

fn utc_timestamp_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    // Howard Hinnant civil-from-days algorithm (pure std, zero external crates)
    let days = secs.div_euclid(86_400);
    let sec_of_day = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };

    let hour = sec_of_day / 3600;
    let minute = (sec_of_day % 3600) / 60;
    let second = sec_of_day % 60;

    format!("{year:04}-{m:02}-{d:02} {hour:02}:{minute:02}:{second:02} UTC")
}

pub fn append_log(app_data_dir: &Path, level: &str, source: &str, message: &str) {
    let dir = logs_dir(app_data_dir);
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = log_file_path(app_data_dir);

    // Trim oversized log cleanly before appending
    if let Ok(meta) = fs::metadata(&path) {
        if meta.len() > MAX_LOG_BYTES {
            let _ = fs::rename(&path, dir.join("shot2doc.prev.log"));
        }
    }

    let line = format!("[{}] [{}] [{}] {}\n", utc_timestamp_now(), level, source, message);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = f.write_all(line.as_bytes());
    }
}

pub fn write_crash_report(app_data_dir: &Path, summary: &str, backtrace: &str) {
    let dir = logs_dir(app_data_dir);
    let _ = fs::create_dir_all(&dir);

    let report = format!(
        "Shot2Doc v{} ({}/{})\nTime: {}\nSummary: {}\n\nBacktrace:\n{}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        utc_timestamp_now(),
        summary,
        if backtrace.trim().is_empty() {
            "(backtrace unavailable)"
        } else {
            backtrace.trim()
        }
    );

    let _ = fs::write(pending_crash_path(app_data_dir), &report);
    append_log(app_data_dir, "CRASH", "rust-panic", summary);
}

pub fn read_pending_crash(app_data_dir: &Path) -> Option<String> {
    let path = pending_crash_path(app_data_dir);
    let text = fs::read_to_string(path).ok()?;
    let trimmed = text.trim().to_string();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

pub fn clear_pending_crash(app_data_dir: &Path) {
    let _ = fs::remove_file(pending_crash_path(app_data_dir));
}

pub fn install_panic_hook(app_data_dir: PathBuf) {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "Unknown panic payload".to_string()
        };

        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown location".to_string());

        let thread_name = std::thread::current()
            .name()
            .unwrap_or("unnamed")
            .to_string();

        let summary = format!("Panic in thread '{thread_name}' at {location}: {payload}");
        let bt = Backtrace::force_capture().to_string();
        write_crash_report(&app_data_dir, &summary, &bt);

        prev(info);
    }));
}

fn avx2_supported() -> bool {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        return std::arch::is_x86_feature_detected!("avx2");
    }
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    {
        false
    }
}

fn read_recent_log_lines(app_data_dir: &Path, max_lines: usize) -> String {
    let path = log_file_path(app_data_dir);
    let Ok(content) = fs::read_to_string(path) else {
        return "(no log entries recorded yet)".to_string();
    };
    let lines: Vec<&str> = content.lines().collect();
    if lines.is_empty() {
        return "(log file is empty)".to_string();
    }
    let start = lines.len().saturating_sub(max_lines);
    lines[start..].join("\n")
}

/// Builds a privacy-safe diagnostic summary (system info, runtime availability, settings,
/// project counts, and recent log lines — never user text or screenshot paths/pixels).
pub fn collect_diagnostic_report(st: &AppState) -> String {
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);

    let det_ok = st
        .resource_paths
        .models_dir
        .join("PP-OCRv6_det_small.onnx")
        .is_file();
    let rec_ok = st
        .resource_paths
        .models_dir
        .join("PP-OCRv6_rec_small.onnx")
        .is_file();
    let med_ok = shot2doc_core::ocr::medium_models_available(&st.resource_paths.models_dir);
    let dict_ok = st.hunspell.is_some();
    let ort_ok = st.resource_paths.ort_dll.is_some();
    let active_provider = match &st.ocr_engine {
        Some(eng) => {
            if eng.is_using_directml() {
                "DirectML (GPU)"
            } else {
                "CPU"
            }
        }
        None => {
            if st.settings.use_directml {
                "Auto (DirectML GPU if available)"
            } else {
                "CPU"
            }
        }
    };

    let open_issues = st
        .project
        .issues
        .iter()
        .filter(|i| i.state == shot2doc_core::model::IssueState::Open)
        .count();

    format!(
        "Shot2Doc Diagnostics\n\
         ====================\n\
         App version: v{}\n\
         Time: {}\n\
         OS / Arch: {} / {}\n\
         Logical CPU threads: {}\n\
         AVX2 supported: {}\n\
         DirectML setting: {}\n\
         Active OCR provider: {}\n\
         OCR model setting: {}\n\
         Medium models bundled: {}\n\
         Restrict charset: {}\n\
         UI theme / lang: {} / {}\n\
         Bundled ORT DLL found: {}\n\
         Bundled OCR models found: det={}, rec={}\n\
         Slovenian dictionary loaded: {}\n\
         Current project counts: {} images, {} blocks, {} open issues\n\
         Logs folder: {}\n\n\
         Recent log entries:\n{}\n",
        env!("CARGO_PKG_VERSION"),
        utc_timestamp_now(),
        std::env::consts::OS,
        std::env::consts::ARCH,
        threads,
        avx2_supported(),
        st.settings.use_directml,
        active_provider,
        st.settings.ocr_model,
        med_ok,
        st.settings.restrict_charset,
        st.settings.theme_mode,
        st.settings.ui_language,
        ort_ok,
        det_ok,
        rec_ok,
        dict_ok,
        st.project.images.len(),
        st.project.blocks.len(),
        open_issues,
        logs_dir(&st.app_data_dir).display(),
        read_recent_log_lines(&st.app_data_dir, 40)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crash_report_and_log_round_trip_without_user_text() {
        let tmp = std::env::temp_dir().join("shot2doc_test_diag_roundtrip");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        append_log(&tmp, "ERROR", "ocr", "Simulated failure");
        write_crash_report(&tmp, "Simulated panic at mod.rs:10", "frame 0: test");

        let pending = read_pending_crash(&tmp).expect("pending crash should be readable");
        assert!(pending.contains("Simulated panic at mod.rs:10"));
        assert!(pending.contains("frame 0: test"));

        clear_pending_crash(&tmp);
        assert!(read_pending_crash(&tmp).is_none());

        let mut st = AppState::new_in_dir(tmp.clone());
        st.project.images.push(shot2doc_core::model::ImageEntry {
            id: "secret_name.png".to_string(),
            path: "C:\\Secret\\Folder\\secret_name.png".to_string(),
            order: 0,
            width: 720,
            height: 1600,
            suggested_crop: None,
            manual_crop: None,
            page_rect: None,
            occlusions: Vec::new(),
            dark_mode: false,
            status: shot2doc_core::model::ImageStatus::Done,
        });

        let report = collect_diagnostic_report(&st);
        assert!(report.contains("Shot2Doc Diagnostics"));
        assert!(report.contains("1 images, 0 blocks, 0 open issues"));
        assert!(!report.contains("secret_name.png"));
        assert!(!report.contains("C:\\Secret\\Folder"));

        let _ = fs::remove_dir_all(&tmp);
    }
}
