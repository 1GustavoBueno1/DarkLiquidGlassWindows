//! Etapa 2.1.2 — PoC de transparência nativa (EXPERIMENTAL).
//!
//! Este módulo apenas controla o ciclo de vida da janela `glass-lab`.
//! As propriedades da janela (transparência, dimensões, posição etc.) ficam
//! declaradas em `tauri.conf.json`, com `create: false`, para que o Tauri não a
//! abra automaticamente.
//!
//! Abertura: somente quando o executável recebe a flag `--glass-lab` (2.1.2) ou
//! `--glass-lab-acrylic` (2.1.3, com Acrylic; ver `acrylic.rs`).
//! Fechamento: nativo (Alt+F4) ou junto com a janela principal.
//! Nenhum comando IPC ou permissão de capability é necessário.

use std::error::Error;
use std::ffi::OsStr;

use tauri::{AppHandle, Manager, WebviewWindowBuilder, Window, WindowEvent};

use super::acrylic::{self, Decision};

/// Label da janela experimental, igual ao declarado em `tauri.conf.json`.
pub const LABEL: &str = "glass-lab";

/// Flag de linha de comando que habilita a janela experimental.
pub const CLI_FLAG: &str = "--glass-lab";

/// Label da janela principal, cujo encerramento também encerra a PoC.
const MAIN_LABEL: &str = "main";

/// Indica se a flag `--glass-lab` está presente nos argumentos.
///
/// O primeiro item (caminho do executável) é ignorado. Recebe `OsStr` em vez
/// de `String` porque `std::env::args()` entra em pânico com argumentos que não
/// são UTF-8 válidos; `args_os()` não.
pub fn is_requested<I, S>(args: I) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    args.into_iter()
        .skip(1)
        .any(|arg| arg.as_ref() == OsStr::new(CLI_FLAG))
}

/// Como a janela experimental deve ser aberta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
   /// Nenhuma flag: a janela não é criada.
    Closed,
    /// `--glass-lab`: transparência da 2.1.2, sem Acrylic (referência de comparação).
    Plain,
    /// `--glass-lab-acrylic`, ou `--glass-lab` com `GLASS_LAB_ACRYLIC=1`.
    Acrylic,
}

/// Determina o modo a partir dos argumentos e do valor da variável
/// `GLASS_LAB_ACRYLIC`. A variável nunca abre a janela sozinha: só promove
/// `--glass-lab` a Acrylic (o cenário B da 2.1.2, sem a flag, continua sem lab).
pub fn mode<I, S>(args: I, acrylic_env: Option<&OsStr>) -> Mode
where
    I: IntoIterator<Item = S> + Clone,
    S: AsRef<OsStr>,
{
    let plain = is_requested(args.clone());
    let acrylic_flag = acrylic::is_requested(args, None);
    let acrylic_env = acrylic_env == Some(OsStr::new("1"));
    if acrylic_flag || (plain && acrylic_env) {
        Mode::Acrylic
    } else if plain {
        Mode::Plain
    } else {
        Mode::Closed
    }
}

/// Cria a janela `glass-lab` a partir da configuração declarada.
///
/// Como só é chamada uma vez, durante o `setup`, não existe caminho que crie
/// uma segunda instância. Se mesmo assim o label já existir, o Tauri retorna
/// erro em vez de duplicar a janela.
///
/// Com `acrylic = false` o caminho é exatamente o da 2.1.2. Com `acrylic = true`
/// a janela é criada **oculta**, o efeito é solicitado e só então ela é exibida
/// (para não haver quadro sem o efeito). Se o sistema não atender à política
/// (`acrylic::decide`), o motivo é registrado e a janela abre como na 2.1.2
/// (translucidez CSS).
pub fn open(app: &AppHandle, acrylic: bool) -> Result<(), Box<dyn Error>> {
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == LABEL)
        .ok_or("janela 'glass-lab' ausente em tauri.conf.json")?;

    if !acrylic {
        WebviewWindowBuilder::from_config(app, config)?.build()?;
        return Ok(());
    }

    let evaluation = acrylic::evaluate();
    eprintln!(
        "[glass-lab] acrylic solicitado; build: {}; EnableTransparency: {}",
        describe(&evaluation.build),
        describe(&evaluation.transparency)
    );
    if let Decision::Fallback(reason) = &evaluation.decision {
        eprintln!("[glass-lab] acrylic NÃO aplicado (fallback: translucidez CSS): {reason}");
        WebviewWindowBuilder::from_config(app, config)?.build()?;
        return Ok(());
    }

    let window = WebviewWindowBuilder::from_config(app, config)?
        .visible(false)
        .build()?;

    // O Tauri 2.13 descarta o resultado de `set_effects` no Windows: este
    // `Ok` só indica que o pedido foi enfileirado, não que o efeito existe.
    // A comprovação é por leitura de pixels (scripts/poc/2.1.3).
    if let Err(error) = window.set_effects(acrylic::effects_config()) {
        eprintln!(
            "[glass-lab] falha ao solicitar o acrylic; a janela abrirá sem o efeito: {error}"
        );
    } else {
        eprintln!(
            "[glass-lab] acrylic solicitado ao Tauri (set_effects), antes de exibir a janela"
        );
    }

    // A janela nunca pode ficar oculta e esquecida: se `show` falhar, destrói.
    if let Err(error) = window.show() {
        let _ = window.destroy();
        return Err(error.into());
    }
    Ok(())
}

fn describe(value: &Result<u32, String>) -> String {
    match value {
        Ok(v) => v.to_string(),
        Err(e) => format!("indisponível ({e})"),
    }
}

/// Encerra a janela experimental quando a janela principal é destruída.
///
/// A `glass-lab` não aparece na barra de tarefas (`skipTaskbar`). Sem este
/// vínculo, fechar a janela principal manteria o processo vivo, com uma janela
/// difícil de localizar.
pub fn close_with_main(window: &Window, event: &WindowEvent) {
    if window.label() != MAIN_LABEL || !matches!(event, WindowEvent::Destroyed) {
        return;
    }

    let app = window.app_handle();
    let Some(lab) = app.get_webview_window(LABEL) else {
        return;
    };

    // `destroy` (em vez de `close`) não emite `CloseRequested`, portanto não
    // pode ser cancelado. Se falhar, encerramos o aplicativo para não deixar a
    // janela órfã.
    if let Err(error) = lab.destroy() {
        eprintln!("[glass-lab] falha ao destruir a janela experimental: {error}");
        app.exit(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_flag_after_executable_path() {
        assert!(is_requested(["app.exe", "--glass-lab"]));
        assert!(is_requested(["app.exe", "--other", "--glass-lab"]));
    }

    #[test]
    fn ignores_missing_or_different_flag() {
        assert!(!is_requested(["app.exe"]));
        assert!(!is_requested(["app.exe", "--glass-lab=1"]));
        assert!(!is_requested(["app.exe", "--GLASS-LAB"]));
        assert!(!is_requested(Vec::<&str>::new()));
    }

    #[test]
    fn ignores_flag_in_executable_position() {
        assert!(!is_requested(["--glass-lab"]));
    }

    #[test]
    fn mode_without_flags_is_closed_even_with_env() {
        let one = Some(OsStr::new("1"));
        assert_eq!(mode(["app.exe"], None), Mode::Closed);
        assert_eq!(mode(["app.exe"], one), Mode::Closed);
        assert_eq!(mode(["app.exe", "--other"], one), Mode::Closed);
    }

    #[test]
    fn mode_plain_keeps_the_2_1_2_behavior() {
        assert_eq!(mode(["app.exe", "--glass-lab"], None), Mode::Plain);
        assert_eq!(
            mode(["app.exe", "--glass-lab"], Some(OsStr::new("0"))),
            Mode::Plain
        );
        assert_eq!(
            mode(["app.exe", "--glass-lab"], Some(OsStr::new("true"))),
            Mode::Plain
        );
    }

    #[test]
    fn mode_acrylic_by_flag_or_by_env_with_glass_lab() {
        let one = Some(OsStr::new("1"));
        assert_eq!(
            mode(["app.exe", "--glass-lab-acrylic"], None),
            Mode::Acrylic
        );
        assert_eq!(
            mode(["app.exe", "--glass-lab", "--glass-lab-acrylic"], None),
            Mode::Acrylic
        );
        assert_eq!(mode(["app.exe", "--glass-lab"], one), Mode::Acrylic);
        // Variações da flag não valem.
        assert_eq!(
            mode(["app.exe", "--glass-lab-acrylic=1"], None),
            Mode::Closed
        );
        assert_eq!(mode(["app.exe", "--Glass-Lab-Acrylic"], None), Mode::Closed);
    }
}
