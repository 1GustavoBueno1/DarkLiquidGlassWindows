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
//! Nenhum comando IPC ou permissão de capability é necessário nesses dois modos.
//!
//! `--glass-lab-effects` (2.1.4) abre a mesma janela com Acrylic e três efeitos
//! independentes: tonalização e borda, desenhadas pela página, e sombra externa,
//! que exige uma segunda janela (o Acrylic pinta todo o retângulo da janela em
//! que está). Só a sombra usa IPC: o comando `glass_lab_shadow`.

use std::error::Error;
use std::ffi::OsStr;
use std::time::{Duration, Instant};

use tauri::utils::config::{WindowConfig, WindowEffectsConfig};
use tauri::{
    AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, Window, WindowEvent,
};

use super::acrylic::{self, Decision};

/// Label da janela experimental, igual ao declarado em `tauri.conf.json`.
pub const LABEL: &str = "glass-lab";

/// Flag de linha de comando que habilita a janela experimental.
pub const CLI_FLAG: &str = "--glass-lab";

/// Flag de linha de comando que abre a Glass Lab com os efeitos da 2.1.4.
pub const EFFECTS_CLI_FLAG: &str = "--glass-lab-effects";

/// Efeitos ligados na abertura: `none` ou uma lista como `tint,border,shadow`.
/// Existe para os testes, como `GLASS_LAB_ACRYLIC`. Nunca abre a janela sozinha:
/// sem ela, `--glass-lab` e `--glass-lab-acrylic` são exatamente os da 2.1.3.
pub const EFFECTS_ENV_VAR: &str = "GLASS_LAB_EFFECTS";

/// Label da janela que desenha só a sombra externa.
const SHADOW_LABEL: &str = "glass-lab-shadow";

/// Deslocamento vertical da sombra (`0 14px 36px`), em pixels lógicos.
const SHADOW_OFFSET_Y: f64 = 14.0;

/// Quanto a janela da sombra passa da lab. O desfoque de 36px é uma gaussiana de
/// desvio 18px, que só some a três desvios: com 36px haveria um corte visível.
const SHADOW_EXTENT: f64 = 54.0;

/// Quanto o desligamento da sombra espera a janela sumir antes de devolver erro.
/// Ela some em milissegundos; a folga é para a máquina sobrecarregada.
const SHADOW_CLOSE_LIMIT: Duration = Duration::from_secs(5);

/// Intervalo entre as verificações de que a janela da sombra sumiu.
const SHADOW_CLOSE_POLL: Duration = Duration::from_millis(10);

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
    /// `--glass-lab-effects`, ou o modo acima com `GLASS_LAB_EFFECTS` válida.
    Effects(Effects),
}

/// Efeitos da 2.1.4 ligados na abertura. Depois disso quem os alterna é a página.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Effects {
    pub tint: bool,
    pub border: bool,
    pub shadow: bool,
}

impl Effects {
    const ALL: Self = Self {
        tint: true,
        border: true,
        shadow: true,
    };

    /// Aceita `none` ou nomes conhecidos, sem repetição, separados por vírgula.
    /// Qualquer outra coisa é `None`: um erro de digitação não pode virar um
    /// teste de outra combinação.
    fn parse(value: &OsStr) -> Option<Self> {
        let mut effects = Self {
            tint: false,
            border: false,
            shadow: false,
        };
        let value = value.to_str()?;
        if value == "none" {
            return Some(effects);
        }
        for name in value.split(',') {
            let field = match name {
                "tint" => &mut effects.tint,
                "border" => &mut effects.border,
                "shadow" => &mut effects.shadow,
                _ => return None,
            };
            if std::mem::replace(field, true) {
                return None;
            }
        }
        Some(effects)
    }

    /// URL da página com os efeitos iniciais.
    fn page(self) -> String {
        let names: Vec<_> = [
            (self.tint, "tint"),
            (self.border, "border"),
            (self.shadow, "shadow"),
        ]
        .into_iter()
        .filter_map(|(on, name)| on.then_some(name))
        .collect();
        format!("glass-lab.html?effects={}", names.join(","))
    }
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

/// Como [`mode`], incluindo o modo de efeitos. `effects_env` só tem efeito quando
/// o Acrylic já foi pedido: `--glass-lab` continua sendo a referência sem efeitos.
pub fn mode_with_effects<I, S>(
    args: I,
    acrylic_env: Option<&OsStr>,
    effects_env: Option<&OsStr>,
) -> Mode
where
    I: IntoIterator<Item = S> + Clone,
    S: AsRef<OsStr>,
{
    let flag = args
        .clone()
        .into_iter()
        .skip(1)
        .any(|arg| arg.as_ref() == OsStr::new(EFFECTS_CLI_FLAG));
    let base = mode(args, acrylic_env);
    if !flag && base != Mode::Acrylic {
        return base;
    }
    match (effects_env.map(Effects::parse), flag) {
        (Some(Some(effects)), _) => Mode::Effects(effects),
        (None, true) => Mode::Effects(Effects::ALL),
        (None, false) => base,
        (Some(None), _) => {
            eprintln!("[glass-lab] {EFFECTS_ENV_VAR} inválida: ignorada");
            if flag {
                Mode::Effects(Effects::ALL)
            } else {
                base
            }
        }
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
    let config = declared_config(app)?;
    if !acrylic {
        WebviewWindowBuilder::from_config(app, config)?.build()?;
        return Ok(());
    }
    open_acrylic(app, config, acrylic::effects_config())
}

/// Abre a mesma janela com os efeitos da 2.1.4: só a página e a tinta nativa mudam.
pub fn open_effects(app: &AppHandle, effects: Effects) -> Result<(), Box<dyn Error>> {
    let mut config = declared_config(app)?.clone();
    config.url = WebviewUrl::App(effects.page().into());
    open_acrylic(app, &config, acrylic::untinted_effects_config())
}

fn declared_config(app: &AppHandle) -> Result<&WindowConfig, Box<dyn Error>> {
    app.config()
        .app
        .windows
        .iter()
        .find(|window| window.label == LABEL)
        .ok_or_else(|| "janela 'glass-lab' ausente em tauri.conf.json".into())
}

fn open_acrylic(
    app: &AppHandle,
    config: &WindowConfig,
    acrylic: WindowEffectsConfig,
) -> Result<(), Box<dyn Error>> {
    let builder = WebviewWindowBuilder::from_config(app, config)?;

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
        .spawn(move || evaluate_then_apply(&app, acrylic))
    {
        eprintln!(
            "[glass-lab] acrylic NÃO aplicado (fallback: translucidez CSS): falha ao criar a thread: {error}"
        );
    }
    Ok(())
}

/// Roda fora da thread principal: `acrylic::evaluate` bloqueia.
fn evaluate_then_apply(app: &AppHandle, acrylic: WindowEffectsConfig) {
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
    if let Err(error) = app.run_on_main_thread(move || apply_acrylic(&handle, acrylic)) {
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
fn apply_acrylic(app: &AppHandle, acrylic: WindowEffectsConfig) {
    if_windows_open(app, |window| {
        // O Tauri 2.13 descarta o resultado de `set_effects` no Windows: este
        // `Ok` só indica que o pedido foi aceito, não que o efeito existe.
        // A comprovação é por leitura de pixels (scripts/poc/2.1.3).
        match window.set_effects(acrylic) {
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

/// Mostra ou remove a sombra externa e devolve se ela ficou visível.
///
/// - Entrada: `visible`. Saída: `bool`. Erro: texto para diagnóstico.
/// - `false` só é devolvido depois que a janela sumiu; se ela não sumir em
///   [`SHADOW_CLOSE_LIMIT`], o resultado é erro.
/// - Efeito colateral: cria ou destrói a janela `glass-lab-shadow`. Não emite eventos.
/// - Só a própria lab pode chamar. Comandos do app não passam pela ACL sem um
///   app manifest, por isso a verificação é feita aqui.
///
/// É `async` porque criar uma janela em um comando síncrono trava no Windows
/// (limitação do WebView2 documentada pelo Tauri).
#[tauri::command]
pub async fn glass_lab_shadow(window: WebviewWindow, visible: bool) -> Result<bool, String> {
    if window.label() != LABEL {
        return Err("comando exclusivo da Glass Lab".into());
    }
    let result = match (window.get_webview_window(SHADOW_LABEL), visible) {
        (None, true) => open_shadow(&window)
            .map(|()| true)
            .map_err(|error| error.to_string()),
        (Some(shadow), false) => close_shadow(&shadow, SHADOW_CLOSE_LIMIT)
            .await
            .map(|()| false),
        (_, unchanged) => Ok(unchanged),
    };
    result.inspect_err(|error| eprintln!("[glass-lab] falha ao alterar a sombra: {error}"))
}

/// Destrói a janela da sombra e espera ela sumir.
///
/// `destroy` só enfileira o pedido para a thread principal. O label sai do Tauri
/// no `Destroyed`, quando a janela nativa já está sendo destruída; antes disso,
/// religar encontraria a janela velha e não criaria outra. A espera dorme entre
/// as verificações, por isso fica em uma thread própria para bloqueios
/// (`spawn_blocking`): nem a principal nem as dos comandos `async` param.
async fn close_shadow(shadow: &WebviewWindow, limit: Duration) -> Result<(), String> {
    shadow.destroy().map_err(|error| error.to_string())?;
    let app = shadow.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let start = Instant::now();
        while app.get_webview_window(SHADOW_LABEL).is_some() {
            if start.elapsed() >= limit {
                return Err(format!("a janela da sombra não fechou em {limit:?}"));
            }
            std::thread::sleep(SHADOW_CLOSE_POLL);
        }
        Ok(())
    })
    .await
    .map_err(|error| format!("falha na espera pelo fechamento da sombra: {error}"))?
}

/// Cria a janela da sombra: transparente, sem Acrylic e indiferente ao mouse.
///
/// A lab é a dona (`owner`): o Windows mantém a sombra logo acima dela, as duas
/// sobem e descem juntas, e a sombra é destruída com a lab. Ficar acima não cobre
/// nada, porque `box-shadow` não pinta o interior do retângulo que a projeta.
/// Nasce visível porque só assim o tao a exibe sem tirar o foco da lab.
fn open_shadow(lab: &WebviewWindow) -> tauri::Result<()> {
    let scale = lab.scale_factor()?;
    let position = lab.outer_position()?.to_logical::<f64>(scale);
    let size = lab.outer_size()?.to_logical::<f64>(scale);

    let page = WebviewUrl::App("glass-lab.html?view=shadow".into());
    let shadow = WebviewWindowBuilder::new(lab, SHADOW_LABEL, page)
        .title("Glass Lab — sombra (experimental)")
        .owner(lab)?
        .position(
            position.x - SHADOW_EXTENT,
            position.y + SHADOW_OFFSET_Y - SHADOW_EXTENT,
        )
        .inner_size(
            size.width + 2.0 * SHADOW_EXTENT,
            size.height + 2.0 * SHADOW_EXTENT,
        )
        .transparent(true)
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .skip_taskbar(true)
        .focused(false)
        .focusable(false)
        .build()?;

    // Sem isto a sombra bloquearia cliques em volta da lab e na própria lab.
    if let Err(error) = shadow.set_ignore_cursor_events(true) {
        shadow.destroy()?;
        return Err(error);
    }
    Ok(())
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

    fn effects_mode(args: &[&str], acrylic: Option<&str>, effects: Option<&str>) -> Mode {
        mode_with_effects(args, acrylic.map(OsStr::new), effects.map(OsStr::new))
    }

    const NO_EFFECTS: Effects = Effects {
        tint: false,
        border: false,
        shadow: false,
    };

    #[test]
    fn without_effects_the_approved_modes_are_the_same() {
        for args in [
            &["app.exe"][..],
            &["app.exe", "--glass-lab"],
            &["app.exe", "--glass-lab-acrylic"],
        ] {
            for env in [None, Some("1"), Some("0")] {
                assert_eq!(
                    effects_mode(args, env, None),
                    mode(args, env.map(OsStr::new))
                );
            }
        }
    }

    #[test]
    fn effects_env_never_opens_the_lab_nor_changes_the_reference() {
        for env in ["none", "tint,border,shadow"] {
            assert_eq!(
                effects_mode(&["app.exe"], Some("1"), Some(env)),
                Mode::Closed
            );
            assert_eq!(
                effects_mode(&["app.exe", "--glass-lab"], None, Some(env)),
                Mode::Plain
            );
        }
    }

    #[test]
    fn effects_mode_by_flag_or_by_env_with_acrylic() {
        let flag = &["app.exe", "--glass-lab-effects"];
        assert_eq!(effects_mode(flag, None, None), Mode::Effects(Effects::ALL));
        assert_eq!(
            effects_mode(flag, None, Some("none")),
            Mode::Effects(NO_EFFECTS)
        );
        let only_tint = Mode::Effects(Effects {
            tint: true,
            ..NO_EFFECTS
        });
        for (args, acrylic) in [
            (&["app.exe", "--glass-lab-acrylic"], None),
            (&["app.exe", "--glass-lab"], Some("1")),
        ] {
            assert_eq!(effects_mode(args, acrylic, Some("tint")), only_tint);
        }
    }

    #[test]
    fn invalid_effects_env_is_ignored() {
        for bad in ["", "tint,", "Tint", "tint,tint", "none,tint", "tint border"] {
            assert_eq!(Effects::parse(OsStr::new(bad)), None, "{bad:?}");
            assert_eq!(
                effects_mode(&["app.exe", "--glass-lab-acrylic"], None, Some(bad)),
                Mode::Acrylic
            );
        }
    }

    #[test]
    fn the_page_receives_the_initial_effects() {
        assert_eq!(
            Effects::ALL.page(),
            "glass-lab.html?effects=tint,border,shadow"
        );
        assert_eq!(NO_EFFECTS.page(), "glass-lab.html?effects=");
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

    /// Abre a lab de verdade e roda `f` fora da thread principal, como o Tauri faz
    /// com um comando `async`. Fecha tudo no fim, mesmo que `f` entre em pânico.
    fn with_open_lab(f: impl FnOnce(&WebviewWindow) + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        let app = tauri::Builder::default()
            .any_thread()
            .setup(move |app| {
                open(app.handle(), false)?;
                let handle = app.handle().clone();
                thread::spawn(move || {
                    let lab = handle.get_webview_window(LABEL).unwrap();
                    let test = std::panic::AssertUnwindSafe(|| f(&lab));
                    let _ = tx.send(std::panic::catch_unwind(test));
                    let main = handle.get_webview_window(MAIN_LABEL).unwrap();
                    main.destroy().unwrap();
                });
                Ok(())
            })
            .on_window_event(close_with_main)
            .build(tauri::generate_context!())
            .unwrap();
        app.run_return(|_, _| {});
        if let Err(cause) = rx.try_recv().unwrap() {
            std::panic::resume_unwind(cause);
        }
    }

    fn set_shadow(lab: &WebviewWindow, visible: bool) -> Result<bool, String> {
        tauri::async_runtime::block_on(glass_lab_shadow(lab.clone(), visible))
    }

    /// Com a thread principal ocupada, a destruição pedida demora a acontecer: é o
    /// caso em que `false` cedo demais faria o `true` seguinte achar a janela velha.
    #[test]
    fn shadow_off_is_confirmed_and_a_quick_on_reopens_it() {
        with_deadline(DEADLINE, || {
            with_open_lab(|lab| {
                assert_eq!(set_shadow(lab, true), Ok(true));
                for cycle in 0..5 {
                    lab.run_on_main_thread(|| thread::sleep(Duration::from_millis(100)))
                        .unwrap();
                    assert_eq!(set_shadow(lab, false), Ok(false));
                    let left = lab.get_webview_window(SHADOW_LABEL).is_some();
                    assert!(!left, "ciclo {cycle}: devolveu false com a janela aberta");
                    assert_eq!(set_shadow(lab, true), Ok(true));
                    assert!(
                        is_alive(lab.app_handle(), SHADOW_LABEL),
                        "ciclo {cycle}: devolveu true e a janela sumiu"
                    );
                }
            })
        });
    }

    /// Com a thread principal parada, a janela não tem como sumir: o resultado é
    /// erro no prazo, nunca `false`. Depois que ela volta, desligar funciona.
    #[test]
    fn shadow_that_does_not_close_in_time_is_an_error() {
        with_deadline(DEADLINE, || {
            with_open_lab(|lab| {
                assert_eq!(set_shadow(lab, true), Ok(true));
                let shadow = lab.get_webview_window(SHADOW_LABEL).unwrap();
                let (release, blocked) = mpsc::channel::<()>();
                lab.run_on_main_thread(move || {
                    let _ = blocked.recv();
                })
                .unwrap();
                let limit = Duration::from_millis(200);
                let start = Instant::now();
                let result = tauri::async_runtime::block_on(close_shadow(&shadow, limit));
                let waited = start.elapsed();
                // Solta a principal antes de verificar: um pânico não pode deixá-la presa.
                drop(release);
                assert!(result.unwrap_err().contains("não fechou em 200ms"));
                assert!(waited >= limit && waited < 10 * limit, "{waited:?}");
                assert_eq!(set_shadow(lab, false), Ok(false));
                assert!(lab.get_webview_window(SHADOW_LABEL).is_none());
            })
        });
    }
}
