//! PoC 2.2 (Guardian Lab), parte 1: ligação fina entre o Tauri e a `Session`.
//!
//! O Guardian só é criado com `--guardian-lab` (D3). A instância única vale
//! sempre e é garantida em `lib.rs`, antes do Tauri.

use std::ffi::OsString;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use guardian::{Dirs, Notice, Phase, Session, platform};
use tauri::AppHandle;

/// Flag de linha de comando que liga o Guardian.
pub const CLI_FLAG: &str = "--guardian-lab";

/// Intervalo entre sinais de vida. O Guardian acusa travamento com 15 s.
const BEAT_INTERVAL: Duration = Duration::from_secs(2);

/// `args` como em `std::env::args_os`: o primeiro é o próprio programa.
pub fn is_requested(args: impl IntoIterator<Item = OsString>) -> bool {
    args.into_iter().skip(1).any(|arg| arg == CLI_FLAG)
}

/// Aviso de que o app não vai abrir. Bloqueia de propósito: o processo termina
/// logo depois, e o aviso sumiria com ele.
pub fn warn(text: &str) {
    if let Err(error) = platform::show_warning(text) {
        eprintln!("[guardian-lab] aviso não mostrado ({error}): {text}");
    }
}

/// Começa a proteção em segundo plano. `None` sem a flag, ou se ela nem pôde
/// começar; nesse caso o app abre sem alterar nada e avisa.
pub fn start(dirs: Dirs, args: impl IntoIterator<Item = OsString>) -> Option<Arc<Session>> {
    if !is_requested(args) {
        return None;
    }
    let (sender, notices) = mpsc::channel::<Notice>();
    // Em thread própria: aberto na principal, o aviso calaria o sinal de vida.
    thread::spawn(move || {
        for notice in notices {
            warn(&notice.message());
        }
    });
    match Session::start(dirs, sender.clone()) {
        Ok(session) => Some(Arc::new(session)),
        Err(error) => {
            eprintln!("[guardian-lab] a Session não começou: {error}");
            // Só falha se a thread dos avisos não existir mais.
            let _ = sender.send(Notice::GuardianUnavailable);
            None
        }
    }
}

/// Pede à thread principal, a cada 2 s, que gere um sinal de vida. Se ela
/// travar, os sinais param; vindos desta thread, eles esconderiam isso.
pub fn beat(app: AppHandle, session: Arc<Session>) {
    thread::spawn(move || {
        let beat = Beat::default();
        while session.phase() != Phase::Closed {
            let living = Arc::clone(&session);
            let post = |job| app.run_on_main_thread(job).is_ok();
            if !beat.ask(move || living.alive(), post) {
                return;
            }
            thread::sleep(BEAT_INTERVAL);
        }
    });
}

type Job = Box<dyn FnOnce() + Send>;

/// Garante um só pedido à espera da thread principal. Sem isso, um travamento
/// longo deixaria uma fila de sinais velhos para quando ela voltasse.
#[derive(Default)]
struct Beat {
    waiting: Arc<AtomicBool>,
}

impl Beat {
    /// `false`: a thread principal não recebe mais pedidos.
    fn ask(&self, alive: impl FnOnce() + Send + 'static, post: impl FnOnce(Job) -> bool) -> bool {
        if self.waiting.swap(true, Ordering::SeqCst) {
            return true;
        }
        let waiting = Arc::clone(&self.waiting);
        post(Box::new(move || {
            waiting.store(false, Ordering::SeqCst);
            alive();
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn requested(args: &[&str]) -> bool {
        is_requested(args.iter().map(OsString::from))
    }

    #[test]
    fn flag_is_exact_and_off_by_default() {
        assert!(!requested(&[]));
        assert!(!requested(&["app.exe"]));
        assert!(!requested(&["app.exe", "--glass-lab", "--guardian-labs"]));
        assert!(!requested(&["app.exe", "--guardian-lab=1"]));
        assert!(requested(&["app.exe", "--glass-lab", CLI_FLAG]));
        // O nome do próprio programa não conta.
        assert!(!requested(&[CLI_FLAG]));
    }

    #[test]
    fn main_thread_has_at_most_one_request_waiting() {
        let beat = Beat::default();
        let alive = Arc::new(AtomicU32::new(0));
        let queue = RefCell::new(Vec::<Job>::new());
        let ask = || {
            let alive = Arc::clone(&alive);
            beat.ask(
                move || {
                    alive.fetch_add(1, Ordering::SeqCst);
                },
                |job| {
                    queue.borrow_mut().push(job);
                    true
                },
            )
        };
        // Thread principal parada: os pedidos não se acumulam.
        assert!(ask() && ask() && ask());
        assert_eq!(queue.borrow().len(), 1);
        assert_eq!(alive.load(Ordering::SeqCst), 0);

        // Voltou: um sinal só, e o próximo pedido é aceito.
        queue.borrow_mut().pop().unwrap()();
        assert_eq!(alive.load(Ordering::SeqCst), 1);
        assert!(ask());
        assert_eq!(queue.borrow().len(), 1);
    }

    #[test]
    fn beating_stops_when_the_event_loop_is_gone() {
        assert!(!Beat::default().ask(|| {}, |_| false));
    }
}
