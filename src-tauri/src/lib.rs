pub mod commands;
pub mod diagnostics;
pub mod state;

use std::sync::{Arc, Mutex};

use state::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app_data_dir = state::resolve_app_data_dir();
    diagnostics::install_panic_hook(app_data_dir.clone());
    diagnostics::append_log(&app_data_dir, "INFO", "app", &format!("Starting Shot2Doc v{}", env!("CARGO_PKG_VERSION")));
    let state = Arc::new(Mutex::new(AppState::new_in_dir(app_data_dir)));

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            commands::get_initial_state,
            commands::new_project,
            commands::set_active_step,
            commands::add_screenshots,
            commands::cancel_ocr,
            commands::reorder_images,
            commands::apply_suggested_order,
            commands::dismiss_auto_reorder_notice,
            commands::remove_image,
            commands::dismiss_duplicate,
            commands::set_image_crop,
            commands::update_block,
            commands::split_block,
            commands::merge_block_with_next,
            commands::move_block,
            commands::delete_block,
            commands::update_picture_crop,
            commands::resolve_issue,
            commands::undo,
            commands::redo,
            commands::get_image_preview,
            commands::export_docx,
            commands::update_settings,
            commands::remove_custom_dict_word,
            commands::show_in_folder,
            commands::open_file_path,
            commands::log_frontend_error,
            commands::dismiss_error_state,
            commands::get_diagnostic_report,
            commands::open_logs_folder,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Shot2Doc");
}
