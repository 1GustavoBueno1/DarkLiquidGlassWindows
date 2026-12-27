//! Guardian de teste: o mesmo código do `guardian.exe`, em uma pasta
//! descartável, obedecendo ao roteiro do arquivo-marca. Não vai para o produto.

mod roteiro;

use std::process::ExitCode;

use guardian::Dirs;

fn main() -> ExitCode {
    let Some((folder, text)) = roteiro::disposable_folder() else {
        return ExitCode::from(roteiro::NO_MARKER);
    };
    let data = folder.join("dados");
    let script = roteiro::Script::load(&text, &data);
    guardian::run(Dirs::from_root(&data), move |step| script.reach(step))
}
