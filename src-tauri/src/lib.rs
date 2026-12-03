use tauri::Manager;
mod setup;
#[cfg(test)]
mod tools;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            app.manage(setup::Setup::new(
                app.path().app_data_dir()?,
                app.path().resource_dir()?,
            )?);
            if let Some(window) = app.get_webview_window("main") {
                window.set_icon(tauri::include_image!("icons/32x32.png"))?;
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![setup::setup_execute])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
