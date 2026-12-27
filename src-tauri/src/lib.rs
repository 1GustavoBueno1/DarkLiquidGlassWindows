mod experiments;
mod guardian_lab;

use experiments::glass_lab::Mode;
use experiments::{acrylic, glass_lab};
use guardian::Dirs;
use tauri::RunEvent;

// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // 2.2: instância única, antes do Tauri e do Guardian. `_instance` é a trava
    // e precisa durar até o fim do processo.
    let (dirs, _instance) = match guardian::claim_instance(Dirs::for_user()) {
        Ok(claimed) => claimed,
        Err(refusal) => std::process::exit(refusal.refuse(guardian_lab::warn)),
    };
    // Só com `--guardian-lab`. O Guardian nasce antes do Tauri, em segundo plano.
    let session = guardian_lab::start(dirs, std::env::args_os());
    let beating = session.clone();

    tauri::Builder::default()
        .setup(move |app| {
            if let Some(session) = beating {
                guardian_lab::beat(app.handle().clone(), session);
            }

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
        .build(tauri::generate_context!())
        .expect("error while running tauri application")
        .run(move |_app, event| {
            // Também chega ao desligar ou sair do Windows.
            if let (RunEvent::Exit, Some(session)) = (event, &session) {
                session.close();
            }
        });
}
