#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod state;
mod views;

use pathrescue_core::analysis::Rescue;
use pathrescue_core::env::Env;
use state::App;
use std::path::PathBuf;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

/// A file named `portable` next to the executable keeps all data in a `data` folder beside it.
fn portable_dir() -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    dir.join("portable").is_file().then(|| dir.join("data"))
}

fn main() {
    // `PATHRESCUE_HOME` points the app at a different profile folder; the UI tests rely on it.
    let test_home = std::env::var_os("PATHRESCUE_HOME").map(PathBuf::from);
    let mut rescue = Rescue::new(test_home.as_deref().map_or_else(Env::system, Env::at));
    let portable = portable_dir();
    if let Some(d) = &portable {
        rescue.data_dir = d.clone();
    }
    let web_data = (portable.is_some() || test_home.is_some()).then(|| rescue.data_dir.join("webview"));
    let app = App::new(rescue);

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(app)
        .invoke_handler(tauri::generate_handler![
            commands::status,
            commands::save_settings,
            commands::adapters,
            commands::start_check,
            commands::control,
            commands::analysis,
            commands::suggest,
            commands::path_kind,
            commands::preview,
            commands::apply,
            commands::history,
            commands::restore,
            commands::forget,
            commands::moves,
            commands::clear_moves,
            commands::diagnostics,
            commands::reveal,
            commands::open_adapter_folder,
        ])
        .setup(move |tauri| {
            let mut w = WebviewWindowBuilder::new(tauri, "main", WebviewUrl::default())
                .title("PathRescue")
                .inner_size(1180.0, 760.0)
                .min_inner_size(620.0, 460.0);
            if let Some(d) = web_data {
                w = w.data_directory(d);
            }
            // WebView2 ignores this variable for elevated processes, such as those on CI machines.
            #[cfg(debug_assertions)]
            if let Ok(args) = std::env::var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS") {
                w = w.additional_browser_args(&args);
            }
            w.build()?;
            state::spawn_watcher(tauri.handle().clone());
            Ok(())
        })
        .on_window_event(|w, e| {
            if let tauri::WindowEvent::Destroyed = e {
                w.state::<App>().stop();
            }
        })
        .run(tauri::generate_context!())
        .expect("PathRescue could not start");
}
