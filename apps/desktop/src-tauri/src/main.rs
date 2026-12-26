#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod background;
mod commands;
mod state;
mod views;
mod win;

use pathrescue_core::analysis::Rescue;
use pathrescue_core::env::Env;
use pathrescue_core::settings::Settings;
use state::App;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

/// A file named `portable` next to the executable keeps all data in a `data` folder beside it.
fn portable_dir() -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    dir.join("portable").is_file().then(|| dir.join("data"))
}

static STARTED: AtomicBool = AtomicBool::new(false);

/// Without a console, a failure before the window appears would otherwise go unnoticed.
fn report_failed_start() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        default(info);
        if !STARTED.load(Ordering::Relaxed) {
            let details = info.payload().downcast_ref::<String>().map(String::as_str).unwrap_or_default();
            // The web view's data folder is still in use by a copy that has not finished closing.
            let busy = ["0x800700AA", "0x8007139F"].iter().any(|c| details.contains(c));
            let (title, text) = failed_start_text(win::turkish(), busy, details);
            win::error_box(title, &text);
        }
    }));
}

fn failed_start_text(tr: bool, busy: bool, details: &str) -> (&'static str, String) {
    let (title, hint) = match (tr, busy) {
        (true, true) => (
            "PathRescue açılamadı",
            "Önceki PathRescue henüz tam kapanmamış. Birkaç saniye sonra yeniden dene. Sorun sürerse bilgisayarı yeniden başlat.",
        ),
        (true, false) => (
            "PathRescue açılamadı",
            "Microsoft Edge WebView2 Runtime eksik veya bozuk olabilir. Kurmak için:\nhttps://developer.microsoft.com/microsoft-edge/webview2/",
        ),
        (false, true) => (
            "PathRescue could not start",
            "An earlier PathRescue has not finished closing. Try again in a few seconds. If that does not help, restart the computer.",
        ),
        (false, false) => (
            "PathRescue could not start",
            "The Microsoft Edge WebView2 Runtime may be missing or damaged. Install it from:\nhttps://developer.microsoft.com/microsoft-edge/webview2/",
        ),
    };
    (title, format!("{hint}\n\n{details}"))
}

fn main() {
    let arg = |a: &str| std::env::args().skip(1).any(|x| x == a);
    // `PATHRESCUE_HOME` points the app at a different profile folder; the UI tests rely on it.
    let test_home = std::env::var_os("PATHRESCUE_HOME").map(PathBuf::from);
    let mut rescue = Rescue::new(test_home.as_deref().map_or_else(Env::system, Env::at));
    let portable = portable_dir();
    if let Some(d) = &portable {
        rescue.data_dir = d.clone();
    }
    let web_data = (portable.is_some() || test_home.is_some()).then(|| rescue.data_dir.join("webview"));
    let installed = portable.is_none() && test_home.is_none();
    if arg("--background") {
        return background::run(rescue);
    }
    report_failed_start();
    let _open = win::Presence::claim(&background::window_name(&rescue.data_dir));
    // It may have been stopped by an update or by the user for the last session.
    let settings = rescue.store().and_then(|s| Settings::load(&s)).unwrap_or_default();
    if installed && settings.background {
        background::start(&rescue.data_dir);
    }
    let check_now = arg("--check") && !settings.roots.is_empty();
    let app = App::new(rescue, installed);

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
            STARTED.store(true, Ordering::Relaxed);
            state::spawn_watcher(tauri.handle().clone());
            if check_now {
                let _ = state::start_check(tauri.handle(), false, false);
            }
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
