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

use tauri::{AppHandle, Manager, WebviewWindow, WebviewWindowBuilder, Window, WindowEvent};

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
/// a janela é criada oculta e exibida assim que a WebView fica pronta, sem
/// esperar a leitura do sistema: essa leitura pode demorar, roda em uma thread
/// separada, e o efeito é aplicado depois. Se o sistema não atender à política
/// (`acrylic::decide`), o motivo é registrado e a janela fica como na 2.1.2
/// (translucidez CSS).
pub fn open(app: &AppHandle, acrylic: bool) -> Result<(), Box<dyn Error>> {
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == LABEL)
        .ok_or("janela 'glass-lab' ausente em tauri.conf.json")?;

    let builder = WebviewWindowBuilder::from_config(app, config)?;
    if !acrylic {
        builder.build()?;
        return Ok(());
    }

    // Oculta só durante a criação. Quando a lab nascia visível, a principal às
    // vezes subia por instantes no teste de pixels; a hipótese é o foco que a
    // WebView pede nesse intervalo (doc, 19.5).
    let window = builder.visible(false).build()?;
    if let Err(show_error) = window.show() {
        // Sem `show`, a lab é destruída e a principal continua. Se `destroy`
        // também falhar, a principal continua do mesmo jeito e a lab fica oculta
        // até ela fechar (`close_with_main`): limitação aceita (doc, seção 9).
        // Quem chama registra o erro, com as duas falhas.
        return Err(match window.destroy() {
            Ok(()) => format!("falha ao exibir a janela: {show_error}"),
            Err(destroy_error) => format!(
                "falha ao exibir a janela ({show_error}) e ao destruí-la ({destroy_error}); ela fica oculta até a janela principal fechar"
            ),
        }
        .into());
    }

    // A thread recebe o próprio `AppHandle` (clone barato) e só busca a janela
    // no fim: uma referência guardada agora poderia ficar obsoleta.
    let app = app.clone();
    if let Err(error) = std::thread::Builder::new()
        .name("glass-lab-acrylic".into())
        .spawn(move || evaluate_then_apply(&app))
    {
        eprintln!(
            "[glass-lab] acrylic NÃO aplicado (fallback: translucidez CSS): falha ao criar a thread: {error}"
        );
    }
    Ok(())
}

/// Roda fora da thread principal: `acrylic::evaluate` bloqueia.
fn evaluate_then_apply(app: &AppHandle) {
    let evaluation = acrylic::evaluate();
    eprintln!(
        "[glass-lab] acrylic solicitado; build: {}; EnableTransparency: {}",
        describe(&evaluation.build),
        describe(&evaluation.transparency)
    );
    if let Decision::Fallback(reason) = &evaluation.decision {
        eprintln!("[glass-lab] acrylic NÃO aplicado (fallback: translucidez CSS): {reason}");
        return;
    }

    let handle = app.clone();
    if let Err(error) = app.run_on_main_thread(move || apply_acrylic(&handle)) {
        eprintln!(
            "[glass-lab] acrylic NÃO aplicado (fallback: translucidez CSS): falha ao voltar à thread principal: {error}"
        );
    }
}

/// Indica se a janela existe e ainda não começou a fechar.
///
/// Só importa se `is_visible` responde, não o valor: ao aceitar o fechamento, o
/// runtime solta a janela nativa e passa a devolver erro, enquanto o label só sai
/// do Tauri depois, no `Destroyed`. É comportamento interno do Tauri 2.13; os
/// testes `no_request_after_main_*` falham se ele mudar.
fn is_alive(app: &AppHandle, label: &str) -> bool {
    app.get_webview_window(label)
        .is_some_and(|window| window.is_visible().is_ok())
}

/// Executa `request` com a lab, só se ela e a principal estiverem abertas.
///
/// Deve rodar na thread principal: assim nenhuma janela começa a fechar entre a
/// verificação e o pedido. Recebe o pedido como parâmetro para que os testes
/// exercitem a verificação sem pedir Acrylic de verdade.
fn if_windows_open(app: &AppHandle, request: impl FnOnce(&WebviewWindow)) {
    // A lab só é destruída depois da principal: verificar apenas a lab deixaria
    // o efeito ser pedido com o aplicativo já fechando.
    if !is_alive(app, MAIN_LABEL) {
        eprintln!("[glass-lab] acrylic NÃO aplicado: a janela principal está fechando");
        return;
    }
    let Some(window) = app
        .get_webview_window(LABEL)
        .filter(|_| is_alive(app, LABEL))
    else {
        eprintln!("[glass-lab] acrylic NÃO aplicado: a janela foi fechada antes da resposta");
        return;
    };
    request(&window);
}

/// Solicita o efeito. Na thread principal, `set_effects` é executado na hora.
fn apply_acrylic(app: &AppHandle) {
    if_windows_open(app, |window| {
        // O Tauri 2.13 descarta o resultado de `set_effects` no Windows: este
        // `Ok` só indica que o pedido foi aceito, não que o efeito existe.
        // A comprovação é por leitura de pixels (scripts/poc/2.1.3).
        match window.set_effects(acrylic::effects_config()) {
            Ok(()) => eprintln!(
                "[glass-lab] acrylic solicitado ao Tauri (set_effects), com a janela já visível"
            ),
            Err(error) => eprintln!(
                "[glass-lab] falha ao solicitar o acrylic; a janela fica sem o efeito: {error}"
            ),
        }
    });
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
    use std::sync::mpsc::{self, RecvTimeoutError};
    use std::thread;
    use std::time::Duration;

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

    /// Prazo dos testes que abrem janelas (levam ~1 s; a folga é para a WebView).
    const DEADLINE: Duration = Duration::from_secs(30);

    /// Roda `f` em outra thread e entra em pânico se ela não terminar no prazo.
    ///
    /// Uma thread travada não pode ser encerrada: ela fica para trás e termina
    /// com o processo de testes.
    fn with_deadline<T: Send + 'static>(
        deadline: Duration,
        f: impl FnOnce() -> T + Send + 'static,
    ) -> T {
        let (tx, rx) = mpsc::channel();
        let worker = thread::spawn(move || {
            let _ = tx.send(f());
        });
        match rx.recv_timeout(deadline) {
            Ok(value) => value,
            Err(RecvTimeoutError::Timeout) => panic!("prazo de {deadline:?} esgotado"),
            // `f` entrou em pânico antes de enviar: repassa o pânico original.
            Err(RecvTimeoutError::Disconnected) => match worker.join() {
                Err(cause) => std::panic::resume_unwind(cause),
                Ok(()) => unreachable!("a thread terminou sem enviar o resultado"),
            },
        }
    }

    #[test]
    #[should_panic(expected = "esgotado")]
    fn deadline_fails_a_hung_test() {
        with_deadline(Duration::from_millis(100), || {
            loop {
                thread::park();
            }
        })
    }

    /// Passa pela verificação das janelas com um substituto do pedido, que só
    /// anota que foi chamado: nenhum Acrylic é solicitado.
    fn would_request(app: &AppHandle) -> bool {
        let mut requested = false;
        if_windows_open(app, |_| requested = true);
        requested
    }

    /// App real (janelas e WebView de verdade). No evento escolhido da principal,
    /// outra thread enfileira a verificação, como faz `evaluate_then_apply`; a
    /// tarefa entra na fila antes da destruição. Devolve (pedido com as duas
    /// abertas, pedido durante o fechamento). Os `unwrap` do fim falham se alguma
    /// das duas verificações não tiver rodado.
    fn requests_around_close(at: fn(&WindowEvent) -> bool) -> (bool, bool) {
        let (tx, rx) = mpsc::channel();
        let open_tx = tx.clone();
        let app = tauri::Builder::default()
            .any_thread()
            .setup(move |app| {
                open(app.handle(), false)?;
                open_tx.send(would_request(app.handle()))?;
                app.get_webview_window(MAIN_LABEL).unwrap().close()?;
                Ok(())
            })
            .on_window_event(move |window, event| {
                if window.label() == MAIN_LABEL && at(event) {
                    let (app, tx) = (window.app_handle().clone(), tx.clone());
                    thread::spawn(move || {
                        let handle = app.clone();
                        app.run_on_main_thread(move || {
                            let _ = tx.send(would_request(&handle));
                        })
                    })
                    .join()
                    .unwrap()
                    .unwrap();
                }
                close_with_main(window, event);
            })
            .build(tauri::generate_context!())
            .unwrap();
        app.run_return(|_, _| {});
        (rx.try_recv().unwrap(), rx.try_recv().unwrap())
    }

    #[test]
    fn no_request_after_main_close_requested() {
        let at = |e: &WindowEvent| matches!(e, WindowEvent::CloseRequested { .. });
        let requests = with_deadline(DEADLINE, move || requests_around_close(at));
        assert_eq!(requests, (true, false));
    }

    #[test]
    fn no_request_after_main_destroyed() {
        let at = |e: &WindowEvent| matches!(e, WindowEvent::Destroyed);
        let requests = with_deadline(DEADLINE, move || requests_around_close(at));
        assert_eq!(requests, (true, false));
    }
}
