// Prevents additional console window on Windows in release
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use patient_manager_app::shared::create_specta_builder;
#[cfg(debug_assertions)]
use patient_manager_app::shared::export_bindings;
use patient_manager_app::shared::logger::BACKEND;
use patient_manager_app::{bring_window_back, initialize_app};

fn main() {
    // Capture panics to both stderr and the tracing log file. Critical on
    // Windows release builds where windows_subsystem=windows hides default
    // panic output, leaving silent crashes with no diagnostic trail.
    std::panic::set_hook(Box::new(|info| {
        eprintln!("PANIC: {info}");
        tracing::error!(target: BACKEND, panic = %info, "Application panic");
    }));

    // Create tauri-specta builder for type-safe bindings
    let builder = create_specta_builder();

    // Export TypeScript bindings in debug mode
    #[cfg(debug_assertions)]
    export_bindings(&builder).expect("Failed to export typescript bindings");

    let mut app = tauri::Builder::default();
    // #915 — opening the application again brings its window back instead. First of the
    // plugins: the second start ends here, before its own set-up opens the database. A
    // debug build (`just dev`, E2E) starts beside the installed application.
    if !cfg!(debug_assertions) {
        app = app.plugin(tauri_plugin_single_instance::init(|running, _, _| {
            bring_window_back(running);
        }));
    }

    app.plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_window_state::Builder::new().build())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let handle = app.handle().clone();
            // Block until initialization completes to avoid race conditions. A failed
            // start-up does not close the application (DGR-040): the window shows it.
            tauri::async_runtime::block_on(initialize_app(&handle));
            Ok(())
        })
        .invoke_handler(builder.invoke_handler())
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
