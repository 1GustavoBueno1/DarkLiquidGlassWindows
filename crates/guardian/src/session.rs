//! Lado do app: cria o Guardian, manda sinais de vida e avisa o fechamento.
//!
//! Quem decide é uma thread só, a coordenadora, que trata uma mensagem por vez:
//! respostas do Guardian, fim do processo dele e pedido de fechamento. Por isso
//! não há corrida entre "`ativo` chegou" e "o app está fechando": um dos dois é
//! tratado primeiro, e o outro já encontra a decisão tomada.
//!
//! As outras threads só esperam ou escrevem:
//!
//! ```text
//! leitura do stdout ──┐
//! fim do processo  ───┼──> fila ──> coordenadora ──> Outbox ──> escrita no stdin
//! Session::close ─────┘                               ^
//! Session::alive ─────────────────────────────────────┘
//! ```

use std::env;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::Duration;

use windows_sys::Win32::System::Threading::{CREATE_BREAKAWAY_FROM_JOB, CREATE_NO_WINDOW};

use crate::platform::{self, Process};
use crate::protocol::{AppMessage, GuardianMessage};
use crate::{Deadline, Dirs, lock};

/// Espera por `pronto` e, depois, por `ativo`.
const ANSWER_WAIT: Duration = Duration::from_secs(2);

/// Espera pelo término de um Guardian que falhou, antes de criar outro.
const END_WAIT: Duration = Duration::from_secs(5);

/// Intervalo entre duas olhadas em um Guardian que nasceu sem canal.
const END_RETRY: Duration = Duration::from_millis(50);

/// Espera pelo Guardian da abertura anterior (seção 3.7): mais do que os 30 s
/// que ele pode levar restaurando (D8).
const PREVIOUS_WAIT: Duration = Duration::from_secs(35);

/// Intervalo entre duas olhadas em `guardian.lock`.
const LOCK_RETRY: Duration = Duration::from_millis(50);

/// Quanto `close` espera `encerrando` entrar no canal.
const ANNOUNCE_WAIT: Duration = Duration::from_secs(1);

/// Limite total de `close`.
const CLOSE_LIMIT: Duration = Duration::from_secs(4);

const ATTEMPTS: u32 = 2;

const GUARDIAN_EXE: &str = "guardian.exe";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Opening,
    /// Há um Guardian vigiando. Só aqui a parte 2 poderá registrar e alterar.
    Active,
    /// O app está aberto, mas sem Guardian: não altera nada.
    Unprotected,
    Closed,
}

/// Avisos ao usuário. As próximas partes acrescentam os delas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// Duas tentativas, nenhum Guardian (D14).
    GuardianUnavailable,
    /// Um Guardian que não termina (D15). `pid` só quando confirmado.
    GuardianStuck { exe: PathBuf, pid: Option<u32> },
}

impl Notice {
    pub fn message(&self) -> String {
        match self {
            Self::GuardianUnavailable => "O Guardian não iniciou. O app está aberto, mas não vai \
                                          alterar nada."
                .to_owned(),
            Self::GuardianStuck { exe, pid } => {
                let which = match pid {
                    Some(pid) => format!("encerre guardian.exe, PID {pid}."),
                    None => "encerre guardian.exe. Se houver mais de um, encerre só o que \
                             estiver no local abaixo (botão direito, Abrir local do arquivo)."
                        .to_owned(),
                };
                format!(
                    "O Guardian anterior não terminou. O app está aberto, mas não vai alterar \
                     nada.\n\n\
                     Para resolver, nesta ordem:\n\
                     1. Feche o Dark Liquid Glass.\n\
                     2. Abra o Gerenciador de Tarefas, vá à aba Detalhes e {which}\n\
                     3. Abra o Dark Liquid Glass de novo.\n\n\
                     Local do arquivo: {}",
                    exe.display()
                )
            }
        }
    }
}

/// Como terminou o fechamento.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Closed {
    /// `false`: ficou um registro pendente (D8). Nesta parte não há registro,
    /// então é sempre `true`.
    pub restored: bool,
    /// `false`: `encerrando` não foi entregue, ou não havia Guardian aceito.
    pub announced: bool,
}

/// O que a `Session` está fazendo, para quem quiser observar. O app real não
/// observa nada; o `app-falso` anota, atrasa ou cai nesses pontos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moment<'a> {
    Phase(Phase),
    /// Vai criar um Guardian.
    SpawnCall,
    Spawned {
        pid: u32,
    },
    /// O término foi confirmado pelo Windows.
    Ended {
        pid: u32,
    },
    /// Na thread de escrita, antes e depois de cada linha. Antes, `encerrando`
    /// ainda está com instante zero: ele só é marcado na hora de escrever.
    Writing(&'a str),
    Written(&'a str),
}

type Observer = Arc<dyn Fn(Moment<'_>) + Send + Sync>;

/// Um Guardian recém-criado, em peças. Os testes internos fornecem peças
/// simuladas no lugar das do Windows.
struct Launched {
    pid: u32,
    /// Stdin e stdout. `None`: nasceu sem as peças para conversar. Não serve,
    /// mas existe, e outro só pode vir depois de confirmado o fim dele (C05).
    channel: Option<(Box<dyn Write + Send>, Box<dyn Read + Send>)>,
    kill: Box<dyn FnMut() -> io::Result<()> + Send>,
    wait_end: Box<dyn FnOnce() -> io::Result<()> + Send>,
}

type Launcher = Box<dyn FnMut() -> io::Result<Launched> + Send>;

/// A proteção do app, do início ao fechamento.
///
/// Soltar a `Session` sem chamar [`Session::close`] não avisa nada: um pânico
/// também solta os valores e pareceria um fechamento normal.
pub struct Session {
    messages: Sender<Message>,
    shared: Arc<Shared>,
    closed: OnceLock<Closed>,
}

struct Shared {
    phase: Mutex<Phase>,
    /// Existe só entre `aceito` e o fechamento.
    outbox: Mutex<Option<Arc<Outbox>>>,
}

impl Session {
    /// Começa a abertura em segundo plano e volta na hora.
    pub fn start(dirs: Dirs, notices: Sender<Notice>) -> io::Result<Self> {
        Self::start_observed(dirs, notices, |_| {})
    }

    /// Igual a [`Session::start`], com um observador. Ele roda dentro das
    /// threads da `Session`: se demorar, atrasa o que estiver observando.
    pub fn start_observed(
        dirs: Dirs,
        notices: Sender<Notice>,
        observe: impl Fn(Moment<'_>) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let exe = env::current_exe()?.with_file_name(GUARDIAN_EXE);
        let started = platform::own_start()?;
        let program = exe.clone();
        let launch = Box::new(move || launch_guardian(&program, started));
        let observe = Arc::new(observe);
        Self::start_with(dirs, notices, observe, launch, exe, PREVIOUS_WAIT)
    }

    fn start_with(
        dirs: Dirs,
        notices: Sender<Notice>,
        observe: Observer,
        launch: Launcher,
        exe: PathBuf,
        lock_wait: Duration,
    ) -> io::Result<Self> {
        let (sender, messages) = mpsc::channel();
        let shared = Arc::new(Shared {
            phase: Mutex::new(Phase::Opening),
            outbox: Mutex::new(None),
        });
        let coordinator = Coordinator {
            dirs,
            exe,
            lock_wait,
            launch,
            observe,
            notices,
            shared: Arc::clone(&shared),
            sender: sender.clone(),
            messages,
        };
        spawn("guardian-sessao", move || coordinator.run())?;
        Ok(Self {
            messages: sender,
            shared,
            closed: OnceLock::new(),
        })
    }

    /// Sinal de vida. Chame da thread principal: é ela que se quer vigiar. Não
    /// bloqueia, e sem Guardian aceito não faz nada.
    pub fn alive(&self) {
        // Sem relógio não há instante a enviar, e um sinal sem instante não
        // vale. O Guardian então conta o silêncio, que é a verdade.
        if let (Some(outbox), Ok(now)) = (&*hold(&self.shared.outbox), platform::awake_time()) {
            outbox.alive(now);
        }
    }

    /// Fecha e avisa o Guardian, em no máximo 4 s. Se a abertura ainda não
    /// tiver acabado, ela é cancelada (E09). Só a primeira chamada tem efeito.
    pub fn close(&self) -> Closed {
        *self.closed.get_or_init(|| {
            let (reply, answer) = mpsc::channel();
            // Se a coordenadora não existe mais ou não responde a tempo, nada
            // foi avisado: o Guardian vai tratar como saída sem aviso.
            let _ = self.messages.send(Message::Close(reply));
            answer.recv_timeout(CLOSE_LIMIT).unwrap_or(Closed {
                restored: true,
                announced: false,
            })
        })
    }

    pub fn phase(&self) -> Phase {
        *hold(&self.shared.phase)
    }
}

/// O que chega à coordenadora. `attempt` diz de qual Guardian veio: o que for
/// de uma tentativa abandonada é descartado.
enum Message {
    Close(Sender<Closed>),
    Answer {
        attempt: u32,
        message: Option<GuardianMessage>,
    },
    /// O Guardian fechou o stdout.
    Silent {
        attempt: u32,
    },
    Ended {
        attempt: u32,
    },
}

/// Como acabou a abertura.
enum Opening {
    Active { attempt: u32, guardian: Accepted },
    Failed(Notice),
    Closed(Sender<Closed>, Option<Arc<Outbox>>),
}

struct Accepted {
    pid: u32,
    outbox: Arc<Outbox>,
}

/// Como acabou a espera por uma resposta.
enum Answer {
    Expected,
    Failed { ended: bool },
    Close(Sender<Closed>),
}

struct Coordinator {
    dirs: Dirs,
    exe: PathBuf,
    lock_wait: Duration,
    launch: Launcher,
    observe: Observer,
    notices: Sender<Notice>,
    shared: Arc<Shared>,
    /// Copiado para as threads de cada tentativa.
    sender: Sender<Message>,
    messages: Receiver<Message>,
}

impl Coordinator {
    fn run(mut self) {
        (self.observe)(Moment::Phase(Phase::Opening));
        let (reply, outbox) = match self.open() {
            Opening::Closed(reply, outbox) => (reply, outbox),
            Opening::Active { attempt, guardian } => {
                self.set_phase(Phase::Active);
                self.stay_open(Some((attempt, guardian)))
            }
            Opening::Failed(notice) => {
                self.set_phase(Phase::Unprotected);
                // Só falha se ninguém mais ouve os avisos.
                let _ = self.notices.send(notice);
                self.stay_open(None)
            }
        };
        self.set_phase(Phase::Closed);
        self.set_outbox(None);
        let announced = outbox.is_some_and(|outbox| outbox.close(true, ANNOUNCE_WAIT));
        // Só falha se `close` já desistiu de esperar.
        let _ = reply.send(Closed {
            restored: true,
            announced,
        });
    }

    fn open(&mut self) -> Opening {
        let deadline = Deadline::after(self.lock_wait);
        loop {
            // Só interessa saber se está livre: a trava é do Guardian, e a que
            // foi obtida aqui é solta na mesma linha.
            match lock::acquire(&self.dirs.guardian_lock(), Duration::ZERO) {
                Ok(Some(_)) => break,
                Ok(None) if deadline.left().is_zero() => {
                    return Opening::Failed(self.stuck(None));
                }
                Ok(None) => {}
                Err(_) => return Opening::Failed(Notice::GuardianUnavailable),
            }
            if let Some(reply) = self.close_within(LOCK_RETRY) {
                return Opening::Closed(reply, None);
            }
        }
        for attempt in 1..=ATTEMPTS {
            if let Some(reply) = self.close_within(Duration::ZERO) {
                return Opening::Closed(reply, None);
            }
            (self.observe)(Moment::SpawnCall);
            // Erro aqui é sempre sem processo criado: não há o que encerrar, e
            // vai para a próxima.
            let Ok(launched) = (self.launch)() else {
                continue;
            };
            if let Some(opening) = self.attempt(attempt, launched) {
                return opening;
            }
        }
        Opening::Failed(Notice::GuardianUnavailable)
    }

    /// Uma tentativa inteira (seção 3.5). `None`: falhou, e o término desse
    /// Guardian está confirmado; pode vir outro.
    fn attempt(&mut self, attempt: u32, launched: Launched) -> Option<Opening> {
        let Launched {
            pid,
            channel,
            mut kill,
            wait_end,
        } = launched;
        (self.observe)(Moment::Spawned { pid });
        // Sem canal, ou sem as três threads, não dá para conversar com ele:
        // conta como falha, e o término é confirmado como o de qualquer outro.
        let ready = self
            .watch_end(attempt, wait_end)
            .and_then(|()| channel.ok_or_else(|| io::Error::other("Guardian criado sem canal")));
        let outbox = ready.and_then(|(input, output)| {
            self.listen(attempt, output)?;
            Outbox::start(input, Arc::clone(&self.observe))
        });

        let mut ended = false;
        if let Ok(outbox) = outbox {
            let (answer, accepted) = self.converse(attempt, &outbox);
            match answer {
                Answer::Expected => {
                    let guardian = Accepted { pid, outbox };
                    return Some(Opening::Active { attempt, guardian });
                }
                Answer::Close(reply) if accepted => {
                    return Some(Opening::Closed(reply, Some(outbox)));
                }
                Answer::Close(reply) => {
                    // Antes de `aceito`, basta soltar o canal: o Guardian não
                    // tem autoridade e sai sozinho.
                    outbox.abandon();
                    return Some(Opening::Closed(reply, None));
                }
                Answer::Failed { ended: already } => {
                    outbox.abandon();
                    self.set_outbox(None);
                    ended = already;
                }
            }
        }

        if !ended {
            // Só chega aqui um Guardian que nunca respondeu `ativo`. Se já tiver
            // terminado, `kill` falha, e o término confirma do mesmo jeito.
            let _ = kill();
            match self.wait_end(attempt) {
                Answer::Expected => {}
                Answer::Failed { .. } => return Some(Opening::Failed(self.stuck(Some(pid)))),
                Answer::Close(reply) => return Some(Opening::Closed(reply, None)),
            }
        }
        (self.observe)(Moment::Ended { pid });
        None
    }

    /// `pronto`, `aceito`, `ativo`. Devolve também se `aceito` foi enviado.
    fn converse(&self, attempt: u32, outbox: &Arc<Outbox>) -> (Answer, bool) {
        match self.expect(attempt, GuardianMessage::Ready) {
            Answer::Expected => {}
            other => return (other, false),
        }
        outbox.accept();
        // A partir daqui os sinais de vida têm para onde ir.
        self.set_outbox(Some(Arc::clone(outbox)));
        (self.expect(attempt, GuardianMessage::Active), true)
    }

    /// Uma thread por Guardian, que só espera ele terminar.
    fn watch_end(
        &self,
        attempt: u32,
        wait_end: Box<dyn FnOnce() -> io::Result<()> + Send>,
    ) -> io::Result<()> {
        let sender = self.sender.clone();
        spawn("guardian-fim", move || {
            // Um erro aqui não confirma nada: o silêncio leva ao aviso.
            if wait_end().is_ok() {
                let _ = sender.send(Message::Ended { attempt });
            }
        })
    }

    /// Outra, que só lê o stdout dele.
    fn listen(&self, attempt: u32, output: Box<dyn Read + Send>) -> io::Result<()> {
        let sender = self.sender.clone();
        spawn("guardian-leitura", move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                let message = GuardianMessage::parse(&line);
                if sender.send(Message::Answer { attempt, message }).is_err() {
                    return;
                }
            }
            let _ = sender.send(Message::Silent { attempt });
        })
    }

    /// Espera uma resposta desta tentativa. Qualquer outra coisa dita por ela,
    /// inclusive a resposta certa fora de hora, é falha.
    fn expect(&self, attempt: u32, wanted: GuardianMessage) -> Answer {
        let deadline = Deadline::after(ANSWER_WAIT);
        loop {
            match self.messages.recv_timeout(deadline.left()) {
                Ok(Message::Close(reply)) => return Answer::Close(reply),
                Ok(Message::Answer {
                    attempt: from,
                    message,
                }) if from == attempt => {
                    return if message == Some(wanted) {
                        Answer::Expected
                    } else {
                        Answer::Failed { ended: false }
                    };
                }
                Ok(Message::Silent { attempt: from }) if from == attempt => {
                    return Answer::Failed { ended: false };
                }
                Ok(Message::Ended { attempt: from }) if from == attempt => {
                    return Answer::Failed { ended: true };
                }
                // De uma tentativa abandonada.
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) if !deadline.left().is_zero() => {}
                Err(_) => return Answer::Failed { ended: false },
            }
        }
    }

    /// Espera o término confirmado do Guardian desta tentativa.
    fn wait_end(&self, attempt: u32) -> Answer {
        let deadline = Deadline::after(END_WAIT);
        loop {
            match self.messages.recv_timeout(deadline.left()) {
                Ok(Message::Close(reply)) => return Answer::Close(reply),
                Ok(Message::Ended { attempt: from }) if from == attempt => {
                    return Answer::Expected;
                }
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) if !deadline.left().is_zero() => {}
                Err(_) => return Answer::Failed { ended: false },
            }
        }
    }

    /// Fica até alguém fechar o app. Se o Guardian morrer antes, a proteção
    /// acabou e a fase diz isso; recriá-lo e avisar é a parte 5.
    fn stay_open(
        &mut self,
        mut guardian: Option<(u32, Accepted)>,
    ) -> (Sender<Closed>, Option<Arc<Outbox>>) {
        loop {
            match self.messages.recv() {
                Ok(Message::Close(reply)) => {
                    return (reply, guardian.map(|(_, guardian)| guardian.outbox));
                }
                Ok(Message::Ended { attempt }) => {
                    if let Some((_, lost)) = guardian.take_if(|(current, _)| *current == attempt) {
                        (self.observe)(Moment::Ended { pid: lost.pid });
                        lost.outbox.abandon();
                        self.set_outbox(None);
                        self.set_phase(Phase::Unprotected);
                    }
                }
                Ok(_) => {}
                // Impossível enquanto `self.sender` existir.
                Err(_) => return (mpsc::channel().0, None),
            }
        }
    }

    /// `Some`: pediram para fechar.
    fn close_within(&self, wait: Duration) -> Option<Sender<Closed>> {
        let deadline = Deadline::after(wait);
        loop {
            match self.messages.recv_timeout(deadline.left()) {
                Ok(Message::Close(reply)) => return Some(reply),
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) if !deadline.left().is_zero() => {}
                Err(_) => return None,
            }
        }
    }

    fn stuck(&self, pid: Option<u32>) -> Notice {
        Notice::GuardianStuck {
            exe: self.exe.clone(),
            pid,
        }
    }

    fn set_phase(&self, phase: Phase) {
        *hold(&self.shared.phase) = phase;
        (self.observe)(Moment::Phase(phase));
    }

    fn set_outbox(&self, outbox: Option<Arc<Outbox>>) {
        *hold(&self.shared.outbox) = outbox;
    }
}

/// Fila de saída com um lugar para cada mensagem, esvaziada por uma thread só,
/// dona do stdin do Guardian (A10). Ninguém mais toca no canal, então um canal
/// cheio só prende essa thread.
#[derive(Default)]
struct Outbox {
    slots: Mutex<Slots>,
    changed: Condvar,
}

#[derive(Default)]
struct Slots {
    accept: bool,
    /// Só o sinal mais novo interessa: um novo substitui o que espera.
    alive: Option<Duration>,
    /// Sem instante: ele é o da escrita, não o do pedido (C03).
    closing: Option<bool>,
    /// O canal não será mais usado.
    abandoned: bool,
    /// A thread de escrita acabou; `true` se `encerrando` entrou no canal.
    finished: Option<bool>,
}

impl Outbox {
    fn start(pipe: Box<dyn Write + Send>, observe: Observer) -> io::Result<Arc<Self>> {
        let outbox = Arc::new(Self::default());
        let writer = Arc::clone(&outbox);
        spawn("guardian-escrita", move || writer.write_to(pipe, &*observe))?;
        Ok(outbox)
    }

    fn accept(&self) {
        hold(&self.slots).accept = true;
        self.changed.notify_all();
    }

    fn alive(&self, at: Duration) {
        hold(&self.slots).alive = Some(at);
        self.changed.notify_all();
    }

    fn abandon(&self) {
        hold(&self.slots).abandoned = true;
        self.changed.notify_all();
    }

    /// Entrega `encerrando` e espera a confirmação de que ele entrou no canal.
    /// `false`: não entrou no prazo, ou o próprio `aceito` ainda estava na fila,
    /// e nesse caso os dois são cancelados e o canal só fecha.
    fn close(&self, restored: bool, wait: Duration) -> bool {
        let mut slots = hold(&self.slots);
        if slots.accept {
            slots.accept = false;
            slots.abandoned = true;
            self.changed.notify_all();
            return false;
        }
        slots.closing = Some(restored);
        self.changed.notify_all();
        let (slots, _) = self
            .changed
            .wait_timeout_while(slots, wait, |slots| slots.finished.is_none())
            .unwrap_or_else(PoisonError::into_inner);
        slots.finished == Some(true)
    }

    /// Corpo da thread de escrita. Ao voltar, solta `pipe`, e o Guardian vê o
    /// fim do canal.
    fn write_to(&self, mut pipe: Box<dyn Write + Send>, observe: &dyn Fn(Moment<'_>)) {
        let mut announced = false;
        while let Some(mut message) = self.next() {
            observe(Moment::Writing(&message.to_line()));
            // O Guardian conta os 15 s a partir deste instante: a espera na fila
            // ou por um canal cheio não pode gastá-los (C03).
            if let AppMessage::Closing { at, .. } = &mut message {
                // Sem relógio não há instante a dar, e o aviso não é enviado.
                let Ok(now) = platform::awake_time() else {
                    break;
                };
                *at = now;
            }
            let line = message.to_line();
            // A fila está solta aqui: um canal cheio não prende quem enfileira.
            let written = pipe.write_all(line.as_bytes()).and_then(|()| pipe.flush());
            if written.is_err() {
                // O Guardian morreu. Quem trata disso é a coordenadora.
                break;
            }
            observe(Moment::Written(&line));
            if matches!(message, AppMessage::Closing { .. }) {
                announced = true;
                break;
            }
        }
        hold(&self.slots).finished = Some(announced);
        self.changed.notify_all();
    }

    /// Espera a próxima mensagem, por ordem de importância. `None`: acabou.
    fn next(&self) -> Option<AppMessage> {
        let mut slots = hold(&self.slots);
        loop {
            if slots.abandoned {
                return None;
            }
            if std::mem::take(&mut slots.accept) {
                return Some(AppMessage::Accepted);
            }
            if let Some(restored) = slots.closing.take() {
                // `write_to` marca o instante logo antes de escrever.
                let at = Duration::ZERO;
                return Some(AppMessage::Closing { restored, at });
            }
            if let Some(at) = slots.alive.take() {
                return Some(AppMessage::Alive { at });
            }
            slots = self
                .changed
                .wait(slots)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

fn launch_guardian(exe: &Path, app_started: u64) -> io::Result<Launched> {
    let spawn = |flags| {
        Command::new(exe)
            .args(["--app-pid", &std::process::id().to_string()])
            .args(["--app-started", &app_started.to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW | flags)
            .spawn()
    };
    // Fora do Job do app, para sobreviver a quem o encerrar inteiro, como o
    // `cargo run`. Nem todo Job permite sair; aí o Guardian nasce dentro.
    const ACCESS_DENIED: i32 = 5;
    let child = match spawn(CREATE_BREAKAWAY_FROM_JOB) {
        Err(error) if error.raw_os_error() == Some(ACCESS_DENIED) => spawn(0)?,
        other => other?,
    };
    let waiter = Process::of_child(&child);
    Ok(assemble(child, waiter))
}

/// `waiter` é um segundo identificador do mesmo processo, para esperar o fim
/// dele em outra thread. O processo já existe: daqui não sai erro, só um
/// Guardian com ou sem canal (C05).
fn assemble(mut child: Child, waiter: io::Result<Process>) -> Launched {
    let pid = child.id();
    let input = child.stdin.take();
    let output = child.stdout.take();
    let Ok(process) = waiter else {
        // Com um identificador só, esperar prenderia o `Child`, e ninguém o
        // encerraria. As duas threads o dividem, e a espera olha de vez em
        // quando, só pelos mesmos 5 s que a coordenadora aguarda.
        let child = Arc::new(Mutex::new(child));
        let watched = Arc::clone(&child);
        return Launched {
            pid,
            channel: None,
            kill: Box::new(move || hold(&child).kill()),
            wait_end: Box::new(move || {
                let deadline = Deadline::after(END_WAIT);
                while hold(&watched).try_wait()?.is_none() {
                    if deadline.left().is_zero() {
                        return Err(io::ErrorKind::TimedOut.into());
                    }
                    thread::sleep(END_RETRY);
                }
                Ok(())
            }),
        };
    };
    Launched {
        pid,
        channel: input
            .zip(output)
            .map(|(input, output)| (Box::new(input) as _, Box::new(output) as _)),
        kill: Box::new(move || child.kill()),
        wait_end: Box::new(move || process.wait(None).map(|_| ())),
    }
}

fn spawn(name: &str, body: impl FnOnce() + Send + 'static) -> io::Result<()> {
    thread::Builder::new()
        .name(name.to_owned())
        .spawn(body)
        .map(|_| ())
}

/// Nenhum trecho com a trava na mão pode deixar o valor pela metade, então um
/// pânico em outra thread não impede de usá-lo.
fn hold<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lock;
    use crate::testing;
    use std::fs::File;
    use std::sync::mpsc::Receiver;
    use std::thread;
    use std::time::Instant;

    // ------------------------------------------------------------- simulados

    /// Saída de um Guardian simulado: o teste decide o que chega e quando.
    struct Output {
        chunks: Receiver<&'static str>,
        left: &'static [u8],
    }

    impl Read for Output {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            if self.left.is_empty() {
                // Emissor solto: fim do canal.
                self.left = self.chunks.recv().map_or(b"", str::as_bytes);
            }
            self.left.read(buffer)
        }
    }

    /// Canal que só aceita escrita enquanto o portão estiver aberto.
    #[derive(Clone, Default)]
    struct Pipe {
        shut: Arc<Mutex<bool>>,
        written: Arc<Mutex<String>>,
    }

    impl Write for Pipe {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            while *self.shut.lock().unwrap() {
                thread::sleep(Duration::from_millis(5));
            }
            let text = str::from_utf8(bytes).unwrap();
            self.written.lock().unwrap().push_str(text);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Pipe {
        fn shut(&self, shut: bool) {
            *self.shut.lock().unwrap() = shut;
        }
        fn text(&self) -> String {
            self.written.lock().unwrap().clone()
        }
    }

    struct Fake {
        /// Por onde o Guardian simulado "responde", um por tentativa.
        answers: Vec<Sender<&'static str>>,
        pipes: Vec<Pipe>,
        kills: u32,
    }

    /// Lança Guardians que respondem `pronto` se `ready`. Encerrados, eles só
    /// confirmam o término se `ends`.
    fn fake_launcher(ready: bool, ends: bool) -> (Launcher, Arc<Mutex<Fake>>) {
        let fake = Arc::new(Mutex::new(Fake {
            answers: Vec::new(),
            pipes: Vec::new(),
            kills: 0,
        }));
        let shared = Arc::clone(&fake);
        let launch = move || {
            let (answer, chunks) = mpsc::channel();
            let (ended, end) = mpsc::channel::<()>();
            let pipe = Pipe::default();
            if ready {
                answer.send("pronto\n").unwrap();
            }
            let mut all = shared.lock().unwrap();
            all.answers.push(answer);
            all.pipes.push(pipe.clone());
            let on_kill = Arc::clone(&shared);
            Ok(Launched {
                pid: 1000 + all.answers.len() as u32,
                channel: Some((Box::new(pipe), Box::new(Output { chunks, left: b"" }))),
                kill: Box::new(move || {
                    on_kill.lock().unwrap().kills += 1;
                    if ends {
                        let _ = ended.send(());
                    }
                    Ok(())
                }),
                wait_end: Box::new(move || {
                    if end.recv().is_err() {
                        thread::park_timeout(Duration::from_secs(60));
                    }
                    Ok(())
                }),
            })
        };
        (Box::new(launch), fake)
    }

    struct Setup {
        session: Session,
        notices: Receiver<Notice>,
        phases: Arc<Mutex<Vec<Phase>>>,
    }

    const EXE: &str = r"C:\pasta\guardian.exe";

    fn open(
        name: &str,
        launch: Launcher,
        lock_wait: Duration,
        observe: impl Fn(Moment<'_>) + Send + Sync + 'static,
    ) -> (Setup, Dirs) {
        let dirs = Dirs::from_root(&testing::folder(name).join("dados"));
        dirs.prepare().unwrap();
        (start(&dirs, launch, lock_wait, observe), dirs)
    }

    fn start(
        dirs: &Dirs,
        launch: Launcher,
        lock_wait: Duration,
        observe: impl Fn(Moment<'_>) + Send + Sync + 'static,
    ) -> Setup {
        let (sender, notices) = mpsc::channel();
        let phases = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&phases);
        let observer = move |moment: Moment<'_>| {
            if let Moment::Phase(phase) = moment {
                seen.lock().unwrap().push(phase);
            }
            observe(moment);
        };
        let session = Session::start_with(
            dirs.clone(),
            sender,
            Arc::new(observer),
            launch,
            PathBuf::from(EXE),
            lock_wait,
        )
        .unwrap();
        Setup {
            session,
            notices,
            phases,
        }
    }

    fn wait_phase(session: &Session, wanted: Phase, within: Duration) {
        let began = Instant::now();
        while session.phase() != wanted {
            assert!(began.elapsed() < within, "{:?}", session.phase());
            thread::sleep(Duration::from_millis(5));
        }
    }

    const SHORT: Duration = Duration::from_secs(1);

    // ---------------------------------------------------------------- caixa

    fn outbox(pipe: &Pipe) -> Arc<Outbox> {
        Outbox::start(Box::new(pipe.clone()), Arc::new(|_| {})).unwrap()
    }

    fn settle() {
        thread::sleep(Duration::from_millis(100));
    }

    #[test]
    fn waiting_alive_is_replaced_by_the_newest() {
        let pipe = Pipe::default();
        let outbox = outbox(&pipe);
        outbox.accept();
        settle();
        pipe.shut(true);
        for tick in 1..=5 {
            outbox.alive(crate::ticks(tick));
            settle();
        }
        pipe.shut(false);
        settle();
        // O primeiro já estava sendo escrito; dos outros, só o mais novo.
        assert_eq!(pipe.text(), "aceito\nvivo 1\nvivo 5\n");
    }

    #[test]
    fn closing_goes_ahead_and_is_the_last_thing_sent() {
        let pipe = Pipe::default();
        let outbox = outbox(&pipe);
        outbox.accept();
        settle();
        pipe.shut(true);
        outbox.alive(crate::ticks(1));
        settle();
        outbox.alive(crate::ticks(2));
        let opener = pipe.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(300));
            opener.shut(false);
        });
        assert!(outbox.close(true, SHORT));
        outbox.alive(crate::ticks(4));
        settle();
        let text = pipe.text();
        let closing = text.strip_prefix("aceito\nvivo 1\n").expect(&text);
        let closing = closing.strip_suffix('\n').expect(&text);
        assert!(
            matches!(
                AppMessage::parse(closing),
                Ok(AppMessage::Closing { restored: true, .. })
            ),
            "{text}"
        );
    }

    #[test]
    fn closing_instant_is_marked_when_it_is_written() {
        // C03: o canal fica cheio por 500 ms depois do pedido de fechamento.
        let (launch, fake) = fake_launcher(true, true);
        let (setup, _dirs) = open("instante", launch, SHORT, |_| {});
        settle();
        let pipe = fake.lock().unwrap().pipes[0].clone();
        fake.lock().unwrap().answers[0].send("ativo\n").unwrap();
        wait_phase(&setup.session, Phase::Active, SHORT);
        pipe.shut(true);
        setup.session.alive();
        settle();
        let opener = pipe.clone();
        let opened = thread::spawn(move || {
            thread::sleep(Duration::from_millis(500));
            let now = platform::awake_time().unwrap();
            opener.shut(false);
            now
        });
        assert!(setup.session.close().announced);
        let opened = opened.join().unwrap();
        let text = pipe.text();
        let Ok(AppMessage::Closing { at, .. }) = AppMessage::parse(text.lines().last().unwrap())
        else {
            panic!("{text}");
        };
        assert!(at >= opened, "marcado {:?} antes de escrever", opened - at);
    }

    #[test]
    fn close_gives_up_on_a_full_channel() {
        let pipe = Pipe::default();
        let outbox = outbox(&pipe);
        outbox.accept();
        settle();
        pipe.shut(true);
        outbox.alive(crate::ticks(1));
        settle();
        let began = Instant::now();
        assert!(!outbox.close(true, SHORT));
        let waited = began.elapsed();
        assert!(waited >= Duration::from_millis(900), "{waited:?}");
        assert!(waited < Duration::from_millis(1500), "{waited:?}");
        pipe.shut(false);
    }

    #[test]
    fn close_cancels_an_accept_that_was_never_taken() {
        // Sem a thread de escrita, os dois ficam na fila.
        let outbox = Outbox::default();
        outbox.accept();
        let began = Instant::now();
        assert!(!outbox.close(true, SHORT));
        assert!(began.elapsed() < Duration::from_millis(500));

        let pipe = Pipe::default();
        outbox.write_to(Box::new(pipe.clone()), &|_| {});
        assert_eq!(pipe.text(), "", "sem aceito não há aviso de fechamento");
    }

    #[test]
    fn broken_channel_is_reported_at_once() {
        struct Broken;
        impl Write for Broken {
            fn write(&mut self, _bytes: &[u8]) -> io::Result<usize> {
                Err(io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let outbox = Outbox::start(Box::new(Broken), Arc::new(|_| {})).unwrap();
        outbox.accept();
        settle();
        let began = Instant::now();
        assert!(!outbox.close(true, SHORT));
        assert!(began.elapsed() < Duration::from_millis(500));
    }

    // --------------------------------------------------------------- session

    #[test]
    fn active_answer_makes_the_session_active() {
        let (launch, fake) = fake_launcher(true, true);
        let (setup, _dirs) = open("ativa", launch, SHORT, |_| {});
        thread::sleep(Duration::from_millis(300));
        assert_eq!(setup.session.phase(), Phase::Opening);
        fake.lock().unwrap().answers[0].send("ativo\n").unwrap();
        wait_phase(&setup.session, Phase::Active, SHORT);
        setup.session.alive();
        settle();
        let closed = setup.session.close();
        assert!(closed.restored && closed.announced);
        assert_eq!(setup.session.phase(), Phase::Closed);
        assert_eq!(
            setup.session.close(),
            closed,
            "fechar de novo não muda nada"
        );
        setup.session.alive();
        settle();

        let text = fake.lock().unwrap().pipes[0].text();
        let words: Vec<_> = text
            .lines()
            .map(|line| line.split(' ').next().unwrap())
            .collect();
        assert_eq!(words, ["aceito", "vivo", "encerrando"]);
        assert_eq!(
            fake.lock().unwrap().kills,
            0,
            "Guardian ativo não é encerrado"
        );
        assert_eq!(setup.notices.try_recv().ok(), None);
    }

    #[test]
    fn queued_accept_is_not_activation() {
        let (launch, fake) = fake_launcher(true, true);
        let (setup, _dirs) = open("fila", launch, SHORT, |moment| {
            if matches!(moment, Moment::Writing(line) if line.starts_with("aceito")) {
                thread::park_timeout(Duration::from_secs(60));
            }
        });
        let began = Instant::now();
        thread::sleep(Duration::from_millis(1900));
        assert_eq!(setup.session.phase(), Phase::Opening);
        assert_eq!(fake.lock().unwrap().kills, 0);
        thread::sleep(Duration::from_millis(400));
        assert_eq!(fake.lock().unwrap().kills, 1, "a tentativa falha em 2 s");
        wait_phase(&setup.session, Phase::Unprotected, Duration::from_secs(4));
        assert!(began.elapsed() < Duration::from_secs(5));
        assert_eq!(setup.notices.recv(), Ok(Notice::GuardianUnavailable));
        assert_eq!(
            *setup.phases.lock().unwrap(),
            [Phase::Opening, Phase::Unprotected]
        );
        assert_eq!(fake.lock().unwrap().pipes.len(), 2);
    }

    #[test]
    fn previous_guardian_does_not_terminate() {
        let (launch, fake) = fake_launcher(false, false);
        let (setup, _dirs) = open("nao-termina", launch, SHORT, |_| {});
        // 2 s por `pronto` e 5 s pelo término.
        thread::sleep(Duration::from_millis(6500));
        assert_eq!(setup.session.phase(), Phase::Opening);
        wait_phase(&setup.session, Phase::Unprotected, Duration::from_secs(2));
        let notice = setup.notices.recv().unwrap();
        assert_eq!(
            notice,
            Notice::GuardianStuck {
                exe: PathBuf::from(EXE),
                pid: Some(1001),
            }
        );
        let text = notice.message();
        assert!(text.contains(EXE) && text.contains("PID 1001"), "{text}");
        assert_eq!(
            fake.lock().unwrap().pipes.len(),
            1,
            "nenhum segundo Guardian"
        );
        let closed = setup.session.close();
        assert!(closed.restored && !closed.announced);
    }

    /// O primeiro Guardian nasce sem canal; os seguintes respondem `pronto`.
    fn broken_launcher(ends: bool) -> (Launcher, Arc<Mutex<Fake>>) {
        let (mut launch, fake) = fake_launcher(true, ends);
        let mut first = true;
        let broken = move || {
            let mut launched = launch()?;
            if std::mem::take(&mut first) {
                launched.channel = None;
            }
            Ok(launched)
        };
        (Box::new(broken), fake)
    }

    #[test]
    fn broken_launch_ends_before_another_is_created() {
        // C05: o término do primeiro é confirmado antes de criar o segundo.
        let (launch, fake) = broken_launcher(true);
        let moments = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&moments);
        let (setup, _dirs) = open("sem-canal", launch, SHORT, move |moment| match moment {
            Moment::SpawnCall => seen.lock().unwrap().push("chamada".to_owned()),
            Moment::Spawned { pid } => seen.lock().unwrap().push(format!("criado {pid}")),
            Moment::Ended { pid } => seen.lock().unwrap().push(format!("terminou {pid}")),
            _ => {}
        });
        settle();
        assert_eq!(
            *moments.lock().unwrap(),
            [
                "chamada",
                "criado 1001",
                "terminou 1001",
                "chamada",
                "criado 1002"
            ]
        );
        fake.lock().unwrap().answers[1].send("ativo\n").unwrap();
        wait_phase(&setup.session, Phase::Active, SHORT);
        assert_eq!(fake.lock().unwrap().kills, 1);
        assert_eq!(setup.notices.try_recv().ok(), None);
    }

    #[test]
    fn broken_launch_that_does_not_end_leaves_the_app_unprotected() {
        // C05: sem confirmação em 5 s, não há segundo Guardian (D14 e D15).
        let (launch, fake) = broken_launcher(false);
        let (setup, _dirs) = open("sem-canal-preso", launch, SHORT, |_| {});
        thread::sleep(Duration::from_millis(4500));
        assert_eq!(fake.lock().unwrap().pipes.len(), 1, "criou o segundo");
        assert_eq!(setup.session.phase(), Phase::Opening);
        wait_phase(&setup.session, Phase::Unprotected, Duration::from_secs(2));
        let stuck = Notice::GuardianStuck {
            exe: PathBuf::from(EXE),
            pid: Some(1001),
        };
        assert_eq!(setup.notices.recv(), Ok(stuck));
        assert_eq!(fake.lock().unwrap().pipes.len(), 1, "criou o segundo");
    }

    #[test]
    fn child_without_a_second_handle_still_has_its_end_confirmed() {
        // C05 com um processo de verdade e a falha do Windows simulada.
        let child = Command::new("cmd.exe")
            .args(["/d", "/c", "pause"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .unwrap();
        let process = Process::of_child(&child).unwrap();
        let failed = Err(io::Error::from_raw_os_error(1816));
        let mut launched = assemble(child, failed);
        assert!(launched.channel.is_none());
        (launched.kill)().unwrap();
        let confirmed = (launched.wait_end)();
        assert!(confirmed.is_ok(), "{confirmed:?}");
        assert!(process.wait(Some(Duration::ZERO)).unwrap(), "ainda vivo");
    }

    #[test]
    fn busy_lock_creates_nothing_and_warns_without_pid() {
        let (launch, fake) = fake_launcher(true, true);
        let dirs = Dirs::from_root(&testing::folder("trava-ocupada").join("dados"));
        dirs.prepare().unwrap();
        let held: Option<File> = lock::acquire(&dirs.guardian_lock(), Duration::ZERO).unwrap();
        assert!(held.is_some());
        let setup = start(&dirs, launch, SHORT, |_| {});
        wait_phase(&setup.session, Phase::Unprotected, Duration::from_secs(3));
        let notice = setup.notices.recv().unwrap();
        assert_eq!(
            notice,
            Notice::GuardianStuck {
                exe: PathBuf::from(EXE),
                pid: None,
            }
        );
        let text = notice.message();
        assert!(text.contains(EXE) && !text.contains("PID"), "{text}");
        assert!(text.contains("Se houver mais de um"), "{text}");
        assert!(fake.lock().unwrap().pipes.is_empty());
    }

    #[test]
    fn free_lock_is_not_kept_by_the_app() {
        let (launch, fake) = fake_launcher(true, true);
        let (_setup, dirs) = open("trava-livre", launch, SHORT, |_| {});
        settle();
        assert_eq!(fake.lock().unwrap().pipes.len(), 1);
        assert!(
            lock::acquire(&dirs.guardian_lock(), Duration::ZERO)
                .unwrap()
                .is_some(),
            "o Guardian precisa conseguir a trava"
        );
    }

    #[test]
    fn close_before_ready_only_closes_the_channel() {
        let (launch, fake) = fake_launcher(false, true);
        let (setup, _dirs) = open("fecha-cedo", launch, SHORT, |_| {});
        settle();
        let began = Instant::now();
        let closed = setup.session.close();
        assert!(began.elapsed() < Duration::from_millis(500));
        assert!(closed.restored && !closed.announced);
        settle();
        let fake = fake.lock().unwrap();
        assert_eq!(fake.pipes[0].text(), "");
        assert_eq!(Arc::strong_count(&fake.pipes[0].written), 1, "canal aberto");
        assert_eq!((fake.pipes.len(), fake.kills), (1, 0));
        assert_eq!(setup.notices.try_recv().ok(), None);
    }

    #[test]
    fn close_after_accept_announces_it() {
        let (launch, fake) = fake_launcher(true, true);
        let (setup, _dirs) = open("fecha-aceito", launch, SHORT, |_| {});
        settle();
        assert!(setup.session.close().announced);
        fake.lock().unwrap().answers[0].send("ativo\n").ok();
        settle();
        assert_eq!(
            *setup.phases.lock().unwrap(),
            [Phase::Opening, Phase::Closed]
        );
        let text = fake.lock().unwrap().pipes[0].text();
        assert!(text.starts_with("aceito\nencerrando "), "{text}");
    }

    #[test]
    fn protocol_violation_is_not_activation() {
        let (launch, fake) = fake_launcher(false, true);
        let (setup, _dirs) = open("fora-de-ordem", launch, SHORT, |_| {});
        settle();
        // `ativo` antes de `aceito`: esse Guardian não segue o protocolo.
        fake.lock().unwrap().answers[0].send("ativo\n").unwrap();
        settle();
        assert_eq!(fake.lock().unwrap().kills, 1);
        assert_eq!(fake.lock().unwrap().pipes[0].text(), "");
        assert_eq!(setup.session.phase(), Phase::Opening);
        setup.session.close();
    }
}
