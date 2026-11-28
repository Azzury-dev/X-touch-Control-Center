//! X-Touch Control Center - Rust backend.
//!
//! All real-time logic runs in the engine thread ([`engine`]); the frontend only
//! displays state and edits the configuration.

pub mod commands;
pub mod config;
pub mod engine;
pub mod events;
pub mod integrations;
pub mod mackie;
pub mod midi;
pub mod profiles;
pub mod surface;
pub mod tray;

use std::sync::Arc;
use std::time::Duration;

use tauri::{Manager, WindowEvent};

use config::ConfigStore;

pub fn run() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let app = tauri::Builder::default()
        // Registered first: launching the app again brings the running instance's
        // window back (only one instance can open the X-Touch).
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| tray::show_main_window(app)))
        .plugin(tauri_plugin_autostart::Builder::new().args([tray::MINIMIZED_ARG]).build())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let path = app.path().app_data_dir()?.join("config.json");
            let store = Arc::new(ConfigStore::load(path));
            log::info!("configuration: {}", store.path().display());
            app.manage(store.clone());
            app.manage(engine::spawn(app.handle().clone(), store));
            tray::create(app.handle())?;
            // Started with the Windows session: go straight to the tray.
            if !std::env::args().any(|arg| arg == tray::MINIMIZED_ARG) {
                tray::show_main_window(app.handle());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let to_tray = window
                    .app_handle()
                    .try_state::<Arc<ConfigStore>>()
                    .is_some_and(|store| store.get().ui.minimize_to_tray);
                if to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_xtouch_status,
            commands::get_vm_status,
            commands::get_obs_status,
            commands::get_ableton_status,
            commands::get_win_audio_status,
            commands::set_obs_settings,
            commands::set_ableton_settings,
            commands::get_surface,
            commands::get_config,
            commands::list_midi_ports,
            commands::set_active_profile,
            commands::set_layer,
            commands::create_profile,
            commands::duplicate_profile,
            commands::delete_profile,
            commands::rename_profile,
            commands::load_preset,
            commands::add_layer,
            commands::remove_layer,
            commands::rename_layer,
            commands::set_binding,
            commands::set_bindings,
            commands::set_global_binding,
            commands::set_lcd_label,
            commands::set_lcd_color,
            commands::export_profile,
            commands::import_profile,
            commands::set_ui_settings,
            commands::get_autostart,
            commands::set_autostart,
            commands::send_test,
            commands::reset_surface,
            commands::run_demo,
        ])
        .build(tauri::generate_context!())
        .expect("failed to start the application");

    app.run(|app, event| {
        if let tauri::RunEvent::Exit = event {
            // Leave the surface clean (LEDs off, blank displays) and release Voicemeeter.
            if let Some(engine) = app.try_state::<engine::EngineHandle>() {
                engine.shutdown(Duration::from_millis(800));
            }
        }
    });
}
