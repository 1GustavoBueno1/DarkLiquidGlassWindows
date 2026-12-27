//! Mensagens trocadas pelo canal (stdin e stdout do Guardian), uma por linha.
//!
//! Os instantes vêm de [`crate::platform::awake_time`] e viajam em unidades de
//! 100 ns, a mesma unidade do relógio do Windows: nada se perde ao converter.

use std::time::Duration;

/// Do app para o Guardian.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppMessage {
    /// `aceito`: a partir daqui o Guardian tem autoridade para vigiar.
    Accepted,
    /// `vivo <instante>`: quando a thread principal do app gerou o sinal.
    Alive { at: Duration },
    /// `encerrando <instante>`, ou `encerrando pendente <instante>` quando o app
    /// fecha sem conseguir restaurar (D8).
    Closing { restored: bool, at: Duration },
}

/// Do Guardian para o app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuardianMessage {
    /// `pronto`: conferiu o app e está com `guardian.lock`.
    Ready,
    /// `ativo`: recebeu `aceito` e já está vigiando.
    Active,
}

/// Uma linha que não dá para usar inteira.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineError {
    Unknown,
    BadAliveInstant,
    /// O aviso de fechamento vale; só o instante dele não serve.
    BadClosingInstant {
        restored: bool,
    },
}

const ACCEPTED: &str = "aceito";
const ALIVE: &str = "vivo";
const CLOSING: &str = "encerrando";
const PENDING: &str = "pendente";

impl AppMessage {
    /// A linha pronta para escrever, já com a quebra de linha.
    pub fn to_line(self) -> String {
        match self {
            Self::Accepted => format!("{ACCEPTED}\n"),
            Self::Alive { at } => format!("{ALIVE} {}\n", to_ticks(at)),
            Self::Closing { restored: true, at } => format!("{CLOSING} {}\n", to_ticks(at)),
            Self::Closing {
                restored: false,
                at,
            } => format!("{CLOSING} {PENDING} {}\n", to_ticks(at)),
        }
    }

    /// Lê uma linha já sem a quebra de linha.
    pub fn parse(line: &str) -> Result<Self, LineError> {
        if line == ACCEPTED {
            return Ok(Self::Accepted);
        }
        // Sem espaço, o resto é vazio, e um instante vazio é ilegível.
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        match word {
            ALIVE => match from_ticks(rest) {
                Some(at) => Ok(Self::Alive { at }),
                None => Err(LineError::BadAliveInstant),
            },
            CLOSING => {
                let (first, after) = rest.split_once(' ').unwrap_or((rest, ""));
                let restored = first != PENDING;
                match from_ticks(if restored { rest } else { after }) {
                    Some(at) => Ok(Self::Closing { restored, at }),
                    None => Err(LineError::BadClosingInstant { restored }),
                }
            }
            _ => Err(LineError::Unknown),
        }
    }
}

impl GuardianMessage {
    /// A linha pronta para escrever, já com a quebra de linha.
    pub fn to_line(self) -> &'static str {
        match self {
            Self::Ready => "pronto\n",
            Self::Active => "ativo\n",
        }
    }

    /// Lê uma linha já sem a quebra de linha.
    pub fn parse(line: &str) -> Option<Self> {
        match line {
            "pronto" => Some(Self::Ready),
            "ativo" => Some(Self::Active),
            _ => None,
        }
    }
}

fn to_ticks(at: Duration) -> u128 {
    at.as_nanos() / 100
}

/// Só dígitos: `parse` sozinho aceitaria "+5".
fn from_ticks(text: &str) -> Option<Duration> {
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let ticks: u64 = text.parse().ok()?;
    Some(crate::ticks(ticks))
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: Duration = Duration::from_nanos(1_234_567_800);

    #[test]
    fn app_messages_round_trip() {
        let cases = [
            (AppMessage::Accepted, "aceito\n"),
            (AppMessage::Alive { at: AT }, "vivo 12345678\n"),
            (
                AppMessage::Closing {
                    restored: true,
                    at: AT,
                },
                "encerrando 12345678\n",
            ),
            (
                AppMessage::Closing {
                    restored: false,
                    at: AT,
                },
                "encerrando pendente 12345678\n",
            ),
        ];
        for (message, line) in cases {
            assert_eq!(message.to_line(), line);
            assert_eq!(AppMessage::parse(line.trim_end()), Ok(message));
        }
    }

    #[test]
    fn guardian_messages_round_trip() {
        for (message, line) in [
            (GuardianMessage::Ready, "pronto\n"),
            (GuardianMessage::Active, "ativo\n"),
        ] {
            assert_eq!(message.to_line(), line);
            assert_eq!(GuardianMessage::parse(line.trim_end()), Some(message));
        }
        assert_eq!(GuardianMessage::parse("ativo "), None);
        assert_eq!(GuardianMessage::parse(""), None);
    }

    #[test]
    fn unreadable_instants_are_told_apart_from_unknown_lines() {
        for bad in [
            "",
            "-5",
            "+5",
            "12a",
            "1 2",
            " 1",
            "1.5",
            "99999999999999999999",
        ] {
            assert_eq!(
                AppMessage::parse(&format!("vivo {bad}")),
                Err(LineError::BadAliveInstant),
                "vivo {bad:?}"
            );
            assert_eq!(
                AppMessage::parse(&format!("encerrando pendente {bad}")),
                Err(LineError::BadClosingInstant { restored: false }),
                "encerrando pendente {bad:?}"
            );
            assert_eq!(
                AppMessage::parse(&format!("encerrando {bad}")),
                Err(LineError::BadClosingInstant { restored: true }),
                "encerrando {bad:?}"
            );
        }
        for unknown in [
            "",
            "vivos 1",
            "Aceito",
            "aceito 1",
            "pronto",
            "encerrandopendente 1",
        ] {
            assert_eq!(
                AppMessage::parse(unknown),
                Err(LineError::Unknown),
                "{unknown:?}"
            );
        }
        assert_eq!(AppMessage::parse("vivo"), Err(LineError::BadAliveInstant));
        assert_eq!(
            AppMessage::parse("encerrando"),
            Err(LineError::BadClosingInstant { restored: true })
        );
        assert_eq!(
            AppMessage::parse("encerrando pendente"),
            Err(LineError::BadClosingInstant { restored: false })
        );
    }
}
