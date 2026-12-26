//! Etapa 2.1.3 — política do Acrylic experimental da Glass Lab (Windows 10).
//!
//! Este módulo **não aplica** o efeito e **não contém `unsafe`**. Ele só:
//!
//! 1. decide, a partir de duas leituras somente leitura do sistema (build do
//!    Windows e `EnableTransparency`), se o efeito deve ser solicitado ou se a
//!    janela deve ficar com a translucidez CSS (fallback);
//! 2. monta a configuração entregue ao Tauri (`windowEffects`/`set_effects`),
//!    que usa o `window-vibrancy` e, no Windows 10, o
//!    `SetWindowCompositionAttribute` (API aprovada sob o ADR-013, restrita à
//!    Glass Lab experimental).
//!
//! As leituras usam `reg.exe query` (somente leitura) para não introduzir
//! `unsafe` nem dependências novas. O processo é iniciado sem janela, com
//! caminho absoluto em `%SystemRoot%\System32` e com prazo de espera.

use std::ffi::OsStr;
use std::fmt;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use tauri::utils::config::WindowEffectsConfig;
use tauri::window::{Color, Effect};

/// Flag de linha de comando que abre a Glass Lab já com o Acrylic solicitado.
pub const CLI_FLAG: &str = "--glass-lab-acrylic";

/// Variável de ambiente (somente o valor exato `1`) que transforma
/// `--glass-lab` em `--glass-lab-acrylic`. Não abre a janela sozinha. Existe
/// para os instrumentos aprovados da 2.1.2, que iniciam o app só com
/// `--glass-lab`, poderem medir o cenário com Acrylic sem serem alterados.
pub const ENV_VAR: &str = "GLASS_LAB_ACRYLIC";

/// Tinta: `#09090B` (token `background` do Design System). Valor decidido na
/// 2.1.3 como ponto de partida; o ajuste visual pertence ao Design System.
pub const TINT_RGB: (u8, u8, u8) = (0x09, 0x09, 0x0B);

/// Opacidade da tinta (0–255), aprox. 60%. No `ACCENT_ENABLE_ACRYLICBLURBEHIND`
/// é o alfa do `GradientColor`.
pub const TINT_ALPHA: u8 = 153;

/// Opacidade mínima da tinta nativa, usada só por `--glass-lab-effects` (2.1.4):
/// lá quem escurece é a página, para que 65% signifique 65% no total e desligar
/// a tonalização a remova de fato. Não é 0 porque o `window-vibrancy` troca 0
/// por 1 no Acrylic.
pub const MIN_TINT_ALPHA: u8 = 1;

/// Primeiro build com `ACCENT_ENABLE_ACRYLICBLURBEHIND` considerado pelo
/// `window-vibrancy` (Windows 10 1809).
pub const MIN_BUILD: u32 = 17763;

/// Primeiro build do Windows 11. O caminho de código do crate muda aqui
/// (`DwmSetWindowAttribute`), e o ADR-015 exige testes específicos.
pub const WINDOWS_11_BUILD: u32 = 22000;

const REG_TIMEOUT: Duration = Duration::from_secs(3);
const KEY_PERSONALIZE: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const KEY_VERSION: &str = r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion";

/// Indica se o Acrylic foi solicitado explicitamente (flag exata ou variável).
///
/// O primeiro item de `args` (caminho do executável) é ignorado.
pub fn is_requested<I, S>(args: I, env_value: Option<&OsStr>) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    args.into_iter()
        .skip(1)
        .any(|arg| arg.as_ref() == OsStr::new(CLI_FLAG))
        || env_value == Some(OsStr::new("1"))
}

/// Motivo pelo qual o Acrylic não será solicitado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FallbackReason {
    BuildUnreadable,
    BuildTooOld(u32),
    BuildNotValidated(u32),
    TransparencyUnreadable,
    TransparencyDisabled,
    TransparencyUnexpected(u32),
}

impl fmt::Display for FallbackReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BuildUnreadable => write!(f, "build do Windows não pôde ser lido"),
            Self::BuildTooOld(b) => {
                write!(
                    f,
                    "build {b} anterior ao mínimo {MIN_BUILD} (Windows 10 1809)"
                )
            }
            Self::BuildNotValidated(b) => write!(
                f,
                "build {b} (Windows 11 ou superior): caminho não validado nesta etapa (ADR-015)"
            ),
            Self::TransparencyUnreadable => {
                write!(f, "EnableTransparency não pôde ser lido")
            }
            Self::TransparencyDisabled => {
                write!(
                    f,
                    "efeitos de transparência desligados no Windows (EnableTransparency = 0)"
                )
            }
            Self::TransparencyUnexpected(v) => {
                write!(f, "EnableTransparency com valor inesperado ({v})")
            }
        }
    }
}

/// Resultado da política.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Apply,
    Fallback(FallbackReason),
}

/// Política pura (sem E/S). Leitura ausente nunca equivale a "disponível".
pub fn decide(build: Option<u32>, transparency: Option<u32>) -> Decision {
    match build {
        None => return Decision::Fallback(FallbackReason::BuildUnreadable),
        Some(b) if b < MIN_BUILD => return Decision::Fallback(FallbackReason::BuildTooOld(b)),
        Some(b) if b >= WINDOWS_11_BUILD => {
            return Decision::Fallback(FallbackReason::BuildNotValidated(b));
        }
        Some(_) => {}
    }
    match transparency {
        None => Decision::Fallback(FallbackReason::TransparencyUnreadable),
        Some(0) => Decision::Fallback(FallbackReason::TransparencyDisabled),
        Some(1) => Decision::Apply,
        Some(v) => Decision::Fallback(FallbackReason::TransparencyUnexpected(v)),
    }
}

/// Leituras e decisão, com os textos de erro para diagnóstico.
#[derive(Debug)]
pub struct Evaluation {
    pub build: Result<u32, String>,
    pub transparency: Result<u32, String>,
    pub decision: Decision,
}

/// Lê o sistema (somente leitura) e decide. **Bloqueia, sem limite total
/// garantido:** são duas consultas em sequência, e o prazo de 3 s cobre só a
/// espera pelo término de cada `reg.exe` (~6 s nominais), não o início do
/// processo, o `wait` após o `kill` nem a leitura da saída. Por isso é chamada
/// uma vez, fora da thread principal, só quando o Acrylic foi solicitado.
pub fn evaluate() -> Evaluation {
    let build = read_reg_number(KEY_VERSION, "CurrentBuildNumber", parse_build_number);
    let transparency = read_reg_number(
        KEY_PERSONALIZE,
        "EnableTransparency",
        parse_enable_transparency,
    );
    let decision = decide(
        build.as_ref().ok().copied(),
        transparency.as_ref().ok().copied(),
    );
    Evaluation {
        build,
        transparency,
        decision,
    }
}

/// Configuração entregue ao Tauri: Acrylic com a tinta `#09090B`.
pub fn effects_config() -> WindowEffectsConfig {
    effects_config_with_alpha(TINT_ALPHA)
}

/// O mesmo Acrylic com a tinta nativa no mínimo (`--glass-lab-effects`).
pub fn untinted_effects_config() -> WindowEffectsConfig {
    effects_config_with_alpha(MIN_TINT_ALPHA)
}

fn effects_config_with_alpha(alpha: u8) -> WindowEffectsConfig {
    WindowEffectsConfig {
        effects: vec![Effect::Acrylic],
        color: Some(Color(TINT_RGB.0, TINT_RGB.1, TINT_RGB.2, alpha)),
        ..Default::default()
    }
}

/// Linha de valor do `reg query`: `<nome>  <tipo>  <dado>`.
struct RegValue<'a> {
    kind: &'a str,
    data: &'a str,
}

/// Localiza a **única** linha de valor chamada `name`. Qualquer irregularidade
/// resulta em `None` (e, no chamador, em fallback): linha do valor com número de
/// campos diferente de três, ou o mesmo nome em mais de uma linha (ambíguo, mesmo
/// que repetido com o mesmo dado).
fn find_reg_value<'a>(output: &'a str, name: &str) -> Option<RegValue<'a>> {
    let mut found = None;
    for line in output.lines() {
        let mut tokens = line.split_whitespace();
        if !tokens.next().is_some_and(|t| t.eq_ignore_ascii_case(name)) {
            continue;
        }
        let (Some(kind), Some(data), None) = (tokens.next(), tokens.next(), tokens.next()) else {
            return None;
        };
        if found.replace(RegValue { kind, data }).is_some() {
            return None;
        }
    }
    found
}

/// Dado de um `REG_DWORD`. O `reg.exe` imprime `0x` minúsculo e de 1 a 8 dígitos
/// hexadecimais; qualquer outra forma (sinal, decimal, `0X`, mais de 8 dígitos)
/// é rejeitada. `from_str_radix` sozinho aceitaria `+1`, por isso os dígitos são
/// validados antes.
fn parse_dword(value: &RegValue<'_>) -> Option<u32> {
    if value.kind != "REG_DWORD" {
        return None;
    }
    let hex = value.data.strip_prefix("0x")?;
    if hex.is_empty() || hex.len() > 8 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(hex, 16).ok()
}

/// `EnableTransparency`: somente `REG_DWORD` com valor `0` ou `1`. Outro valor,
/// outro tipo ou saída malformada é `None` (fallback).
pub fn parse_enable_transparency(output: &str) -> Option<u32> {
    let value = find_reg_value(output, "EnableTransparency")?;
    parse_dword(&value).filter(|v| *v <= 1)
}

/// `CurrentBuildNumber`: somente `REG_SZ` composto apenas por dígitos decimais
/// ASCII (sem sinal, sem prefixo `0x`) que caiba em `u32`.
pub fn parse_build_number(output: &str) -> Option<u32> {
    let value = find_reg_value(output, "CurrentBuildNumber")?;
    if value.kind != "REG_SZ"
        || value.data.is_empty()
        || !value.data.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    value.data.parse().ok()
}

fn read_reg_number(key: &str, value: &str, parse: fn(&str) -> Option<u32>) -> Result<u32, String> {
    let output = reg_query(key, value)?;
    parse(&output).ok_or_else(|| format!("saída inesperada de reg query para {value}"))
}

fn reg_query(key: &str, value: &str) -> Result<String, String> {
    let root = std::env::var_os("SystemRoot").ok_or("variável SystemRoot ausente")?;
    let exe = Path::new(&root).join("System32").join("reg.exe");

    let mut command = Command::new(&exe);
    command
        .args(["query", key, "/v", value])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: sem janela de console (o app é do subsistema gráfico).
        command.creation_flags(0x0800_0000);
    }

    let mut child = command
        .spawn()
        .map_err(|e| format!("falha ao iniciar {}: {e}", exe.display()))?;

    let deadline = Instant::now() + REG_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(status)) => return Err(format!("reg query terminou com {status}")),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            Ok(None) => {
                // Prazo esgotado: encerra o filho (próprio) e confirma o término.
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("reg query excedeu {} s", REG_TIMEOUT.as_secs()));
            }
            Err(e) => return Err(format!("falha ao aguardar reg query: {e}")),
        }
    }

    // A saída tem poucas linhas, muito abaixo do buffer do pipe: já está inteira.
    let mut text = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        let mut bytes = Vec::new();
        stdout
            .read_to_end(&mut bytes)
            .map_err(|e| format!("falha ao ler a saída de reg query: {e}"))?;
        text = String::from_utf8_lossy(&bytes).into_owned();
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flag_must_match_exactly_after_the_executable() {
        assert!(is_requested(["app.exe", "--glass-lab-acrylic"], None));
        assert!(is_requested(
            ["app.exe", "--glass-lab", "--glass-lab-acrylic"],
            None
        ));
        assert!(!is_requested(["app.exe", "--glass-lab"], None));
        assert!(!is_requested(["app.exe", "--glass-lab-acrylic=1"], None));
        assert!(!is_requested(["app.exe", "--GLASS-LAB-ACRYLIC"], None));
        assert!(!is_requested(["--glass-lab-acrylic"], None));
        assert!(!is_requested(Vec::<&str>::new(), None));
    }

    #[test]
    fn env_var_only_accepts_exact_one() {
        let args = ["app.exe"];
        assert!(is_requested(args, Some(OsStr::new("1"))));
        for other in ["0", "", "true", "01", " 1", "1 "] {
            assert!(!is_requested(args, Some(OsStr::new(other))), "{other:?}");
        }
        assert!(!is_requested(args, None));
    }

    #[test]
    fn applies_on_windows_10_with_transparency_enabled() {
        assert_eq!(decide(Some(19045), Some(1)), Decision::Apply);
        assert_eq!(decide(Some(MIN_BUILD), Some(1)), Decision::Apply);
        assert_eq!(decide(Some(WINDOWS_11_BUILD - 1), Some(1)), Decision::Apply);
    }

    #[test]
    fn falls_back_on_unsupported_builds() {
        use FallbackReason::*;
        assert_eq!(decide(None, Some(1)), Decision::Fallback(BuildUnreadable));
        assert_eq!(
            decide(Some(MIN_BUILD - 1), Some(1)),
            Decision::Fallback(BuildTooOld(MIN_BUILD - 1))
        );
        assert_eq!(decide(Some(0), Some(1)), Decision::Fallback(BuildTooOld(0)));
        assert_eq!(
            decide(Some(WINDOWS_11_BUILD), Some(1)),
            Decision::Fallback(BuildNotValidated(WINDOWS_11_BUILD))
        );
        assert_eq!(
            decide(Some(26100), Some(1)),
            Decision::Fallback(BuildNotValidated(26100))
        );
    }

    #[test]
    fn falls_back_when_transparency_is_off_or_unknown() {
        use FallbackReason::*;
        assert_eq!(
            decide(Some(19045), Some(0)),
            Decision::Fallback(TransparencyDisabled)
        );
        assert_eq!(
            decide(Some(19045), None),
            Decision::Fallback(TransparencyUnreadable)
        );
        assert_eq!(
            decide(Some(19045), Some(2)),
            Decision::Fallback(TransparencyUnexpected(2))
        );
        assert_eq!(
            decide(Some(19045), Some(u32::MAX)),
            Decision::Fallback(TransparencyUnexpected(u32::MAX))
        );
    }

    #[test]
    fn build_is_checked_before_transparency() {
        assert_eq!(
            decide(Some(10240), Some(0)),
            Decision::Fallback(FallbackReason::BuildTooOld(10240))
        );
        assert_eq!(
            decide(None, None),
            Decision::Fallback(FallbackReason::BuildUnreadable)
        );
    }

    #[test]
    fn parses_reg_query_output() {
        let dword = "\r\nHKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\r\n    EnableTransparency    REG_DWORD    0x1\r\n\r\n";
        assert_eq!(parse_enable_transparency(dword), Some(1));
        let off = "    EnableTransparency    REG_DWORD    0x0\n";
        assert_eq!(parse_enable_transparency(off), Some(0));
        let sz = "HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\n    CurrentBuildNumber    REG_SZ    19045\n";
        assert_eq!(parse_build_number(sz), Some(19045));
        let lower = sz.replace("CurrentBuildNumber", "currentbuildnumber");
        assert_eq!(parse_build_number(&lower), Some(19045));
    }

    /// Entradas malformadas: nenhuma pode virar valor; o chamador cai no fallback.
    #[test]
    fn enable_transparency_accepts_only_a_well_formed_dword() {
        let ok = |v: &str| {
            format!(
                "\r\nHKEY_CURRENT_USER\\Software\\X\r\n    EnableTransparency    REG_DWORD    {v}\r\n\r\n"
            )
        };
        assert_eq!(parse_enable_transparency(&ok("0x1")), Some(1));
        assert_eq!(parse_enable_transparency(&ok("0x0")), Some(0));
        assert_eq!(parse_enable_transparency(&ok("0x00000001")), Some(1));
        for bad in [
            "0x2",
            "0xffffffff",
            "0x1ffffffff",
            "0x",
            "0x+1",
            "0x-1",
            "+1",
            "-1",
            "1",
            "0",
            "1.0",
            "0x1,",
            "0xg",
            "0X1",
            " ",
            "0x000000001",
        ] {
            assert_eq!(parse_enable_transparency(&ok(bad)), None, "{bad:?}");
        }
    }

    #[test]
    fn enable_transparency_rejects_wrong_type_or_shape() {
        for line in [
            "    EnableTransparency    REG_SZ    0x1",
            "    EnableTransparency    REG_SZ    1",
            "    EnableTransparency    REG_QWORD    0x1",
            "    EnableTransparency    REG_DWORD_BIG_ENDIAN    0x1",
            "    EnableTransparency    REG_BINARY    01000000",
            "    EnableTransparency    reg_dword    0x1",
            "    EnableTransparency    REG_DWORD    0x1    lixo",
            "    EnableTransparency    REG_DWORD    0x0    0x1",
            "    EnableTransparency    REG_DWORD",
            "    EnableTransparency    0x1",
            "    EnableTransparency",
            "    EnableTransparencyX    REG_DWORD    0x1",
            "    XEnableTransparency    REG_DWORD    0x1",
            "REG_DWORD 0x1",
            "ERROR: The system was unable to find the specified registry key or value.",
        ] {
            assert_eq!(parse_enable_transparency(line), None, "{line:?}");
        }
    }

    #[test]
    fn enable_transparency_rejects_ambiguous_or_foreign_lines() {
        let two_equal = "    EnableTransparency    REG_DWORD    0x1\n    EnableTransparency    REG_DWORD    0x1\n";
        let two_diff = "    EnableTransparency    REG_DWORD    0x1\n    EnableTransparency    REG_DWORD    0x0\n";
        let good_then_bad =
            "    EnableTransparency    REG_DWORD    0x1\n    EnableTransparency    REG_SZ    x\n";
        let bad_then_good =
            "    EnableTransparency    REG_SZ    x\n    EnableTransparency    REG_DWORD    0x1\n";
        for text in [two_equal, two_diff, good_then_bad, bad_then_good] {
            assert_eq!(parse_enable_transparency(text), None, "{text:?}");
        }
        // Outro valor com o mesmo dado não conta.
        assert_eq!(
            parse_enable_transparency("    Other    REG_DWORD    0x1\n"),
            None
        );
        assert_eq!(parse_enable_transparency(""), None);
    }

    #[test]
    fn build_number_accepts_only_a_decimal_reg_sz() {
        let sz = |v: &str| {
            format!("HKEY_LOCAL_MACHINE\\SOFTWARE\\X\n    CurrentBuildNumber    REG_SZ    {v}\n")
        };
        assert_eq!(parse_build_number(&sz("19045")), Some(19045));
        for bad in [
            "+19045",
            "-1",
            "0x4a65",
            "19045a",
            "19.045",
            "99999999999",
            "1e4",
        ] {
            assert_eq!(parse_build_number(&sz(bad)), None, "{bad:?}");
        }
        assert_eq!(
            parse_build_number("    CurrentBuildNumber    REG_DWORD    0x4a65\n"),
            None
        );
        assert_eq!(
            parse_build_number("    CurrentBuildNumber    REG_SZ    1 2\n"),
            None
        );
        assert_eq!(parse_build_number(""), None);
    }

    #[test]
    fn effects_config_is_acrylic_with_dark_tint() {
        let cfg = effects_config();
        assert_eq!(cfg.effects, vec![Effect::Acrylic]);
        let Some(Color(r, g, b, a)) = cfg.color else {
            panic!("tinta ausente");
        };
        assert_eq!((r, g, b), (0x09, 0x09, 0x0B));
        assert!(
            a > 0,
            "alfa 0 seria trocado pelo crate, escondendo a tinta pedida"
        );
    }

    #[test]
    fn real_system_reads_do_not_panic_and_are_consistent() {
        // Leitura real, somente leitura. Em Windows 10 22H2 espera-se 19045,
        // mas o teste só exige coerência para rodar em qualquer build.
        let e = evaluate();
        if let Ok(b) = e.build {
            assert!(b > 0);
        }
        match (&e.build, &e.transparency, &e.decision) {
            (Ok(b), Ok(t), d) => assert_eq!(*d, decide(Some(*b), Some(*t))),
            (_, _, d) => assert!(matches!(d, Decision::Fallback(_))),
        }
    }

    /// Fronteiras da faixa de builds, em números literais: mudar `MIN_BUILD` ou
    /// `WINDOWS_11_BUILD` por engano precisa quebrar este teste.
    #[test]
    fn build_range_boundaries_with_transparency_enabled() {
        assert_eq!(
            decide(Some(17762), Some(1)),
            Decision::Fallback(FallbackReason::BuildTooOld(17762))
        );
        assert_eq!(decide(Some(17763), Some(1)), Decision::Apply);
        assert_eq!(decide(Some(21999), Some(1)), Decision::Apply);
        assert_eq!(
            decide(Some(22000), Some(1)),
            Decision::Fallback(FallbackReason::BuildNotValidated(22000))
        );
    }

    /// O Acrylic aprovado na 2.1.3 não pode mudar com a chegada do modo de efeitos.
    #[test]
    fn only_the_effects_mode_uses_the_minimum_native_tint() {
        let alpha = |cfg: WindowEffectsConfig| cfg.color.map(|c| c.3);
        assert_eq!(alpha(effects_config()), Some(153));
        assert_eq!(alpha(untinted_effects_config()), Some(1));
    }
}
