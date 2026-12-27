//! `guardian.exe`: vigia o app a partir de outro processo.

// Sem janela de console.
#![windows_subsystem = "windows"]

use std::process::ExitCode;

use guardian::Dirs;
use guardian::watch::exit;

fn main() -> ExitCode {
    match Dirs::for_user() {
        // A função vazia é fixa na compilação: não há como mandar este
        // executável atrasar, travar ou usar outra pasta (D19, D23).
        Ok(dirs) => guardian::run(dirs, |_| {}),
        Err(_) => ExitCode::from(exit::UNUSABLE_FOLDER),
    }
}
