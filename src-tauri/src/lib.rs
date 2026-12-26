mod experiments;

use experiments::glass_lab::Mode;
use experiments::{acrylic, glass_lab};

// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            // PoC 2.1.2 a 2.1.4: a janela experimental só existe com `--glass-lab`,
            // `--glass-lab-acrylic` ou `--glass-lab-effects`. Uma falha nela não
            // deve impedir a janela principal de funcionar.
            let mode = glass_lab::mode_with_effects(
                std::env::args_os().collect::<Vec<_>>(),
                std::env::var_os(acrylic::ENV_VAR).as_deref(),
                std::env::var_os(glass_lab::EFFECTS_ENV_VAR).as_deref(),
            );
            let opened = match mode {
                Mode::Closed => Ok(()),
                Mode::Plain => glass_lab::open(app.handle(), false),
                Mode::Acrylic => glass_lab::open(app.handle(), true),
                Mode::Effects(effects) => glass_lab::open_effects(app.handle(), effects),
            };
            if let Err(error) = opened {
                eprintln!("[glass-lab] falha ao abrir a janela experimental: {error}");
            }
            Ok(())
        })
        .on_window_event(glass_lab::close_with_main)
        .invoke_handler(tauri::generate_handler![greet, glass_lab::glass_lab_shadow])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
