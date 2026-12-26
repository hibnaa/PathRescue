fn main() {
    // Listing the commands makes each of them require an explicit permission.
    let commands = &[
        "status",
        "save_settings",
        "adapters",
        "start_check",
        "control",
        "analysis",
        "suggest",
        "path_kind",
        "preview",
        "apply",
        "history",
        "restore",
        "forget",
        "moves",
        "clear_moves",
        "diagnostics",
        "reveal",
        "open_adapter_folder",
    ];
    tauri_build::try_build(
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(commands)),
    )
    .expect("tauri build");
}
