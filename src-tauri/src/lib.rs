use tauri::Manager;
#[cfg(feature = "desktop-e2e")]
#[path = "../../tests/desktop/driver.rs"]
mod desktop_ci;
mod setup;
#[cfg(test)]
mod tools;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() == Some(std::ffi::OsStr::new("--client-credential")) {
        use std::io::{IsTerminal, Write};
        let platform = args.next().and_then(|s| s.into_string().ok());
        let result = (|| {
            let id = platform.as_deref().ok_or(())?;
            if args.next().is_some() || std::io::stdout().is_terminal() {
                return Err(());
            }
            let key = zeroize::Zeroizing::new(
                setup::client_key_entry(id)
                    .map_err(|_| ())?
                    .get_password()
                    .map_err(|_| ())?,
            );
            std::io::stdout()
                .lock()
                .write_all(key.as_bytes())
                .map_err(|_| ())
        })();
        std::process::exit(if result.is_ok() { 0 } else { 1 });
    }
    let builder = tauri::Builder::default();
    // Registered first: a second launch, which is how Windows and Linux deliver an import link,
    // hands the link to the open window instead of starting another one.
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.unminimize();
            let _ = window.set_focus();
        }
    }));
    #[cfg(feature = "desktop-e2e")]
    let builder = builder.plugin(desktop_ci::plugin());
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_deep_link::init())
        .setup(|app| {
            // Installers register the link scheme; a development build registers itself.
            #[cfg(all(debug_assertions, any(windows, target_os = "linux")))]
            {
                use tauri_plugin_deep_link::DeepLinkExt;
                let _ = app.deep_link().register_all();
            }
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
