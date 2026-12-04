use std::{env, fs, path::PathBuf};
use tauri::{Listener, Manager, Runtime, plugin::TauriPlugin, webview::PageLoadEvent};

pub fn plugin<R: Runtime>() -> TauriPlugin<R> {
    tauri::plugin::Builder::new("desktop-ci")
        .on_page_load(|view, page| {
            if view.label() != "main" || page.event() != PageLoadEvent::Finished {
                return;
            }
            let (Ok(agent), Ok(result)) = (env::var("DESKTOP_AGENT"), env::var("DESKTOP_RESULT"))
            else {
                return;
            };
            let file = PathBuf::from(result);
            view.app_handle().once("desktop-ci-result", move |event| {
                let draft = file.with_extension("tmp");
                fs::write(&draft, event.payload()).expect("写入桌面验收结果");
                fs::rename(draft, file).expect("发布桌面验收结果");
            });
            let key = env::var("DESKTOP_TEST_KEY").expect("CI 网关需要提供测试 Key");
            let args = serde_json::json!({"agent": agent, "key": key});
            let script = include_str!("drive.js");
            view.eval(format!("({script})({args})"))
                .expect("启动桌面验收");
        })
        .build()
}
