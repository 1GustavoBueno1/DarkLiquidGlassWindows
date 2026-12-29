//! App de teste, sem Tauri, que usa a `Session` real em uma pasta descartável.
//! Não vai para o produto.
//!
//! Os argumentos vêm do teste. Primeiro as opções, depois os passos, em ordem:
//!
//! ```text
//! --pasta=<caminho>         pasta de dados, a partir da pasta do executável
//! --sem-perfil              finge que o Windows não informou o perfil
//! --aviso-espera            o aviso de recusa só some com uma linha no stdin
//! --escrita-atrasada=<ms>   atrasa cada escrita no canal
//! --morrer-antes=<palavra>  termina na hora, com a mensagem ainda na fila
//! --morrer-depois=<palavra> termina na hora, logo depois de escrevê-la
//!
//! aceito         espera `aceito` ser escrito no canal
//! ativo          espera a abertura terminar, com ou sem Guardian
//! vivos <s>      gera sinais de vida a cada 2 s
//! encher <ms>    gera sinais sem parar, até lotar o canal
//! esperar <ms>   fica parado
//! fechar         fecha a `Session`
//! travar         para de responder
//! cair           queda de verdade (`abort`)
//! ```
//!
//! Sozinhos: `parado` só existe, e `pasta-real` mostra a pasta do produto, sem
//! tocar nela.

#[allow(dead_code, reason = "o roteiro é do guardian-teste; aqui só a marca")]
mod roteiro;

use std::env;
use std::fs::File;
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use guardian::platform::{Process, awake_time};
use guardian::protocol::AppMessage;
use guardian::{Dirs, DirsError, Moment, Phase, Session};

/// Intervalo entre sinais de vida, o mesmo do app real.
const BEAT: Duration = Duration::from_secs(2);

const DIED: i32 = 94;

fn main() -> ExitCode {
    let Some((folder, _)) = roteiro::disposable_folder() else {
        return ExitCode::from(roteiro::NO_MARKER);
    };
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("parado") => {
            thread::sleep(roteiro::FOREVER);
            return ExitCode::SUCCESS;
        }
        Some("pasta-real") => {
            let dirs = Dirs::for_user().expect("pasta real");
            println!("{}", dirs.root().display());
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    let (options, steps): (Vec<_>, Vec<_>) = args.iter().partition(|arg| arg.starts_with("--"));
    let options = Options::parse(&options);

    let dirs = if options.no_profile {
        Err(DirsError::NoProfile(io::ErrorKind::NotFound.into()))
    } else {
        Ok(Dirs::from_root(&folder.join(options.folder)))
    };
    // A mesma abertura do app real, com outro jeito de mostrar o aviso.
    let (dirs, _instance) = match guardian::claim_instance(dirs) {
        Ok(claimed) => claimed,
        Err(refusal) => {
            let code = refusal.refuse(|text| {
                println!("{text}");
                if options.notice_waits {
                    io::stdin().read_line(&mut String::new()).expect("stdin");
                }
            });
            return ExitCode::from(code as u8);
        }
    };

    let log = Arc::new(Log::open(dirs.root()));
    let accepted = Arc::new(AtomicBool::new(false));
    let full_since = Arc::new(AtomicU64::new(u64::MAX));
    let (sender, notices) = mpsc::channel();
    let notice_log = Arc::clone(&log);
    thread::spawn(move || {
        for notice in notices {
            notice_log.write(&format!("aviso {notice:?}"));
        }
    });
    let observer = Observer {
        log: Arc::clone(&log),
        accepted: Arc::clone(&accepted),
        full_since: Arc::clone(&full_since),
        write_delay: options.write_delay,
        die_before: options.die_before.to_owned(),
        die_after: options.die_after.to_owned(),
        created: Mutex::new(Vec::new()),
    };
    let session =
        Session::start_observed(dirs, sender, move |moment| observer.see(moment)).expect("Session");

    for step in steps {
        let (name, value) = step.split_once(' ').unwrap_or((step, "0"));
        let value: u64 = value.parse().expect("número do passo");
        match name {
            "aceito" => {
                while !accepted.load(Ordering::SeqCst) {
                    thread::sleep(Duration::from_millis(5));
                }
            }
            "ativo" => {
                while session.phase() == Phase::Opening {
                    thread::sleep(Duration::from_millis(5));
                }
            }
            "vivos" => {
                let end = Instant::now() + Duration::from_secs(value);
                while Instant::now() < end {
                    session.alive();
                    thread::sleep(BEAT.min(end.saturating_duration_since(Instant::now())));
                }
            }
            "encher" => {
                let began = Instant::now();
                let (mut calls, mut longest) = (0u64, Duration::ZERO);
                while began.elapsed() < Duration::from_millis(value) {
                    let call = Instant::now();
                    session.alive();
                    longest = longest.max(call.elapsed());
                    calls += 1;
                }
                full_since.store(now_ticks(), Ordering::SeqCst);
                let longest = longest.as_micros();
                log.write(&format!("encheu chamadas={calls} maior_us={longest}"));
            }
            "esperar" => thread::sleep(Duration::from_millis(value)),
            "fechar" => {
                let began = Instant::now();
                let closed = session.close();
                log.write(&format!(
                    "fechou restored={} announced={} ms={}",
                    closed.restored,
                    closed.announced,
                    began.elapsed().as_millis()
                ));
            }
            "travar" => thread::sleep(roteiro::FOREVER),
            "cair" => std::process::abort(),
            other => panic!("passo desconhecido: {other}"),
        }
    }
    ExitCode::SUCCESS
}

struct Options<'a> {
    folder: &'a Path,
    no_profile: bool,
    notice_waits: bool,
    write_delay: Duration,
    die_before: &'a str,
    die_after: &'a str,
}

impl<'a> Options<'a> {
    fn parse(args: &[&'a String]) -> Self {
        let mut options = Self {
            folder: Path::new("dados"),
            no_profile: false,
            notice_waits: false,
            write_delay: Duration::ZERO,
            die_before: "",
            die_after: "",
        };
        for arg in args {
            let (name, value) = arg.split_once('=').unwrap_or((arg, ""));
            match name {
                "--pasta" => options.folder = Path::new(value),
                "--sem-perfil" => options.no_profile = true,
                "--aviso-espera" => options.notice_waits = true,
                "--escrita-atrasada" => {
                    options.write_delay = Duration::from_millis(value.parse().expect("ms"));
                }
                "--morrer-antes" => options.die_before = value,
                "--morrer-depois" => options.die_after = value,
                other => panic!("opção desconhecida: {other}"),
            }
        }
        options
    }
}

struct Observer {
    log: Arc<Log>,
    /// `aceito` já foi escrito no canal.
    accepted: Arc<AtomicBool>,
    /// Quando o canal lotou; `u64::MAX` enquanto não lotar.
    full_since: Arc<AtomicU64>,
    write_delay: Duration,
    die_before: String,
    die_after: String,
    /// Os Guardians desta sessão, abertos direto no Windows: a prova de que o
    /// anterior terminou não pode vir da própria `Session`.
    created: Mutex<Vec<Process>>,
}

impl Observer {
    fn see(&self, moment: Moment<'_>) {
        match moment {
            Moment::Phase(phase) => self.log.write(&format!("fase={phase:?}")),
            Moment::SpawnCall => {
                let created = self.created.lock().expect("criados");
                let ended = |guardian: &&Process| guardian.wait(Some(Duration::ZERO)).expect("fim");
                let living = created.len() - created.iter().filter(ended).count();
                self.log.write(&format!("chamada vivos={living}"));
            }
            Moment::Spawned { pid } => {
                self.log.write(&format!("criado pid={pid}"));
                // Falha se ele já terminou e sumiu: então não conta como vivo.
                self.created
                    .lock()
                    .expect("criados")
                    .extend(Process::open(pid));
            }
            Moment::Ended { pid } => self.log.write(&format!("terminou pid={pid}")),
            Moment::Writing(line) => {
                die_if(&self.die_before, line);
                thread::sleep(self.write_delay);
            }
            Moment::Written(line) => {
                die_if(&self.die_after, line);
                self.written(line.trim_end());
                if AppMessage::parse(line.trim_end()) == Ok(AppMessage::Accepted) {
                    self.accepted.store(true, Ordering::SeqCst);
                }
            }
        }
    }

    /// Cada sinal de vida seria uma linha a mais no log; só interessam os
    /// gerados depois de o canal lotar.
    fn written(&self, line: &str) {
        match AppMessage::parse(line) {
            Ok(AppMessage::Alive { at }) => {
                let at = (at.as_nanos() / 100) as u64;
                if at > self.full_since.load(Ordering::SeqCst) {
                    let age = (now_ticks() - at) / 10_000;
                    self.log.write(&format!("entregue vivo idade_ms={age}"));
                }
            }
            _ => self.log.write(&format!("escreveu {line}")),
        }
    }
}

/// Termina sem avisar o Guardian. Não usa `abort`: o relatório de erros do
/// Windows pode segurar o processo por mais de um segundo, e a morte precisa
/// acontecer exatamente neste ponto.
fn die_if(word: &str, line: &str) {
    if !word.is_empty() && line.starts_with(word) {
        std::process::exit(DIED);
    }
}

fn now_ticks() -> u64 {
    (awake_time().expect("relógio").as_nanos() / 100) as u64
}

/// `app-falso.log`, no mesmo formato do log do Guardian.
struct Log(Mutex<File>);

impl Log {
    fn open(data: &Path) -> Self {
        let path = data.join("app-falso.log");
        let file = File::options().create(true).append(true).open(path);
        Self(Mutex::new(file.expect("app-falso.log")))
    }

    fn write(&self, text: &str) {
        let awake = awake_time().expect("relógio").as_millis();
        let pid = std::process::id();
        let line = format!("unix_ms=0 acordado_ms={awake} pid={pid} {text}\n");
        let mut file = self.0.lock().expect("app-falso.log");
        file.write_all(line.as_bytes()).expect("app-falso.log");
    }
}
