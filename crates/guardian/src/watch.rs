//! O processo Guardian: a regra dos 15 segundos e o laço que a aplica.

use std::cell::Cell;
use std::env;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, BufRead, Write};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, SystemTime};

use crate::platform::{self, Process};
use crate::protocol::{AppMessage, GuardianMessage, LineError};
use crate::{Deadline, Dirs, lock};

/// Tempo sem sinal de vida a partir do qual o app é considerado travado.
pub const LIMIT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Ok,
    Hung,
}

/// Decide se o app travou. Não lê o relógio nem o canal: recebe tudo pronto.
///
/// O prazo conta do instante em que o sinal foi **gerado**, nunca da leitura
/// (B03). Assim, nem um atraso do Guardian nem um sinal velho o prolongam.
#[derive(Debug)]
pub struct Watch {
    last: Duration,
    closing: bool,
}

impl Watch {
    /// Criado ao receber `aceito`: a contagem começa em `now`.
    pub fn new(now: Duration) -> Self {
        Self {
            last: now,
            closing: false,
        }
    }

    /// Sinal de vida gerado em `at`. Depois de [`Watch::closing`], é ignorado.
    pub fn alive(&mut self, at: Duration, now: Duration) {
        if !self.closing {
            self.renew(at, now);
        }
    }

    /// Aviso de fechamento, que vale como último sinal de vida. Só o primeiro
    /// conta. Um `at` no futuro não renova o prazo, mas o aviso vale.
    pub fn closing(&mut self, at: Duration, now: Duration) {
        if !self.closing {
            self.closing = true;
            self.renew(at, now);
        }
    }

    pub fn is_closing(&self) -> bool {
        self.closing
    }

    pub fn tick(&self, now: Duration) -> Verdict {
        if self.remaining(now).is_zero() {
            Verdict::Hung
        } else {
            Verdict::Ok
        }
    }

    /// Quanto falta para [`Verdict::Hung`].
    pub fn remaining(&self, now: Duration) -> Duration {
        LIMIT.saturating_sub(self.silence(now))
    }

    /// Há quanto tempo foi gerado o último sinal que valeu.
    pub fn silence(&self, now: Duration) -> Duration {
        now.saturating_sub(self.last)
    }

    fn renew(&mut self, at: Duration, now: Duration) {
        if at <= now && at > self.last {
            self.last = at;
        }
    }
}

/// Depois de vencido o prazo, quanto ainda se espera por um sinal recente. Se
/// foi o Guardian que ficou parado, os sinais já estão no canal.
const GRACE: Duration = Duration::from_millis(500);

/// Quanto se espera pelo fim do canal depois que o app termina.
const DRAIN: Duration = Duration::from_secs(1);

/// Tamanho de um lote de leitura da fila. Encher um lote não decide nada: só
/// marca a hora de olhar o relógio.
const BACKLOG: usize = 10_000;

/// Quanto pode durar a leitura do que já está na fila. Só uma enxurrada sem fim
/// chega aqui: o app gera um sinal a cada 2 s, e um lote leva milésimos.
const FLOOD_LIMIT: Duration = Duration::from_millis(200);

/// Quanto o Guardian espera por `aceito` depois de responder `pronto`.
const ACCEPT_WAIT: Duration = Duration::from_secs(5);

/// Quanto o Guardian tenta `guardian.lock`. O app só o cria com ela livre.
const LOCK_WAIT: Duration = Duration::from_secs(1);

/// Nome do executável do app, compilado aqui de propósito: não pode vir de
/// argumento, variável nem arquivo.
const APP_EXE: &str = "liquid-glass-windows.exe";

/// Pontos em que os executáveis de teste podem atrasar, travar ou sair (D23).
/// O `guardian.exe` passa uma função vazia.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Antes de responder `pronto`.
    Ready,
    /// Antes de responder `ativo`.
    Active,
    /// Antes de cada leitura do canal.
    Read,
    /// Antes de agir. Nesta parte, agir é anotar o resultado no log.
    Act,
}

/// Códigos de saída do Guardian. Nenhuma recusa deixa rastro em disco.
pub mod exit {
    pub const BAD_ARGUMENTS: u8 = 2;
    pub const WRONG_APP: u8 = 3;
    pub const UNUSABLE_FOLDER: u8 = 4;
    pub const LOCK_BUSY: u8 = 5;
    pub const NOT_ACCEPTED: u8 = 6;
    pub const CANNOT_WATCH: u8 = 7;
}

/// O processo Guardian inteiro. Os argumentos vêm da linha de comando.
///
/// Ordem que importa: conferir o app, só então tocar na pasta de dados, e só
/// depois de `aceito` abrir o log e responder `ativo` (seção 3.5).
pub fn run(dirs: Dirs, at_step: impl Fn(Step) + Send + Sync + 'static) -> ExitCode {
    let Some((pid, started)) = parse_args(env::args_os().skip(1)) else {
        return ExitCode::from(exit::BAD_ARGUMENTS);
    };
    let Ok(Some(app)) = open_app(pid, started) else {
        return ExitCode::from(exit::WRONG_APP);
    };
    if dirs.verify().is_err() {
        return ExitCode::from(exit::UNUSABLE_FOLDER);
    }
    let Ok(Some(_lock)) = lock::acquire(&dirs.guardian_lock(), LOCK_WAIT) else {
        return ExitCode::from(exit::LOCK_BUSY);
    };

    let at_step = Arc::new(at_step);
    let events = listen(app, Arc::clone(&at_step));
    at_step(Step::Ready);
    // Se o app já morreu, a escrita falha e o canal acaba logo em seguida.
    let _ = say(GuardianMessage::Ready);
    let Some(app_ended_at) = wait_for_accept(&events, ACCEPT_WAIT) else {
        return ExitCode::from(exit::NOT_ACCEPTED);
    };

    // Sem relógio não há prazo, e sem log não há como provar o que o Guardian
    // fez: ele sai sem `ativo`, e o app sabe que não está protegido.
    let Ok(accepted_at) = platform::awake_time() else {
        return ExitCode::from(exit::CANNOT_WATCH);
    };
    let Ok(mut log) = Log::open(&dirs, pid, started) else {
        return ExitCode::from(exit::CANNOT_WATCH);
    };
    let clock = steady_clock(accepted_at);
    at_step(Step::Active);
    if let Err(error) = say(GuardianMessage::Active) {
        // O app morreu antes de ouvir. A morte dele é tratada normalmente.
        log.write(&format!("ativo não entregue ({error})"));
    }
    follow_app(
        &events,
        Watch::new(accepted_at),
        app_ended_at,
        &clock,
        &|| at_step(Step::Act),
        &mut |text| log.write(text),
    );
    ExitCode::SUCCESS
}

/// Exatamente `--app-pid <u32> --app-started <u64>`; qualquer outra coisa é
/// recusada.
fn parse_args(args: impl Iterator<Item = OsString>) -> Option<(u32, u64)> {
    let args: Vec<String> = args
        .map(|arg| arg.into_string().ok())
        .collect::<Option<_>>()?;
    let [pid_name, pid, started_name, started] = args.as_slice() else {
        return None;
    };
    if pid_name != "--app-pid" || started_name != "--app-started" {
        return None;
    }
    Some((pid.parse().ok()?, started.parse().ok()?))
}

/// Abre o processo e confere os três pontos no mesmo identificador: existe, foi
/// criado naquele horário e roda o executável do app, na pasta do próprio
/// Guardian. `None`: é outro programa.
fn open_app(pid: u32, started: u64) -> io::Result<Option<Process>> {
    let app = Process::open(pid)?;
    let expected = env::current_exe()?.with_file_name(APP_EXE);
    let same =
        app.started()? == started && fs::canonicalize(app.exe()?)? == fs::canonicalize(expected)?;
    Ok(same.then_some(app))
}

/// Duas threads que só esperam: uma lê o canal, a outra aguarda o fim do app.
/// Elas não decidem nada; tudo vira [`Event`] em uma fila só.
fn listen(app: Process, at_step: Arc<impl Fn(Step) + Send + Sync + 'static>) -> Receiver<Event> {
    let (sender, events) = mpsc::channel();
    let from_app = sender.clone();
    thread::spawn(move || {
        let event = match app.wait(None) {
            Ok(_) => Event::AppEnded,
            Err(error) => Event::WaitFailed(error),
        };
        // Só falha se o Guardian já estiver saindo.
        let _ = from_app.send(event);
    });
    thread::spawn(move || {
        let mut input = io::stdin().lock();
        loop {
            at_step(Step::Read);
            let mut line = Vec::new();
            let event = match input.read_until(b'\n', &mut line) {
                Ok(_) if line.pop_if(|last| *last == b'\n').is_some() => Event::Line(line),
                Ok(_) if !line.is_empty() => Event::Cut,
                // Um erro de leitura não tem volta: vale como fim do canal.
                _ => Event::EndOfChannel,
            };
            let last = matches!(event, Event::EndOfChannel);
            if sender.send(event).is_err() || last {
                return;
            }
        }
    });
    events
}

/// `println!` derrubaria o processo se o app já tivesse morrido; aqui a falha
/// é devolvida.
fn say(message: GuardianMessage) -> io::Result<()> {
    let mut output = io::stdout().lock();
    output.write_all(message.to_line().as_bytes())?;
    output.flush()
}

/// Espera `aceito` sem gravar nada. `Some(app_ended_at)`: recebeu, e o app já
/// tinha terminado naquele instante, ou ainda não. `None`: o Guardian não tem
/// autoridade e deve sair.
fn wait_for_accept(events: &Receiver<Event>, wait: Duration) -> Option<Option<Duration>> {
    let mut deadline = Deadline::after(wait);
    let mut app_ended_at = None;
    loop {
        match events.recv_timeout(deadline.left()) {
            Ok(Event::Line(line)) if is_accept(&line) => return Some(app_ended_at),
            // Linhas inúteis em sequência não podem adiar a saída.
            Ok(Event::Line(_)) if deadline.left().is_zero() => return None,
            Ok(Event::Line(_)) => {}
            Ok(Event::AppEnded) => {
                // Um `aceito` escrito antes da morte ainda está no canal. O 1 s
                // começa aqui e continua o mesmo depois do `aceito`.
                app_ended_at = Some(platform::awake_time().ok()?);
                deadline = Deadline::after(DRAIN);
            }
            Ok(Event::Cut | Event::EndOfChannel | Event::WaitFailed(_)) => return None,
            Err(RecvTimeoutError::Disconnected) => return None,
            Err(RecvTimeoutError::Timeout) if deadline.left().is_zero() => return None,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

fn is_accept(line: &[u8]) -> bool {
    str::from_utf8(line).is_ok_and(|text| AppMessage::parse(text) == Ok(AppMessage::Accepted))
}

/// O relógio do Windows. Se uma leitura falhar, repete a anterior: o tempo
/// parado nunca acusa um app saudável.
fn steady_clock(start: Duration) -> impl Fn() -> Duration {
    let last = Cell::new(start);
    move || {
        if let Ok(now) = platform::awake_time() {
            last.set(now);
        }
        last.get()
    }
}

/// `guardian.log`: só acréscimo, uma escrita por linha.
struct Log {
    file: File,
}

impl Log {
    fn open(dirs: &Dirs, app_pid: u32, app_started: u64) -> io::Result<Self> {
        let started = platform::own_start()?;
        let file = File::options().create(true).append(true).open(dirs.log())?;
        let mut log = Self { file };
        log.try_write(&format!(
            "vigiando inicio={started} app_pid={app_pid} app_inicio={app_started}"
        ))?;
        Ok(log)
    }

    fn try_write(&mut self, text: &str) -> io::Result<()> {
        let unix = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default();
        let line = format!(
            "unix_ms={} acordado_ms={} pid={} {text}\n",
            unix.as_millis(),
            platform::awake_time()?.as_millis(),
            std::process::id()
        );
        self.file.write_all(line.as_bytes())
    }

    /// Com o Guardian já vigiando, uma falha no log não pode pará-lo, e não há
    /// outro lugar onde anotá-la: ele não tem console nem mostra avisos.
    fn write(&mut self, text: &str) {
        let _ = self.try_write(text);
    }
}

/// O que chega ao Guardian, na ordem em que foi percebido.
#[derive(Debug)]
pub(crate) enum Event {
    /// Uma linha completa, sem a quebra de linha.
    Line(Vec<u8>),
    /// O canal acabou no meio de uma linha.
    Cut,
    EndOfChannel,
    AppEnded,
    WaitFailed(io::Error),
}

/// Vigia até o app terminar e anota o que aconteceu. `app_ended_at`: quando se
/// percebeu o fim do app, se foi antes de começar a vigiar.
///
/// Gravar no log pode demorar, e enquanto isso a fila cresce. Por isso nada é
/// gravado entre a última leitura da fila e a decisão: as linhas esperam em
/// `held` e são gravadas depois de agir.
///
/// `clock`, `act` e `log` vêm de fora para que os testes simulem 25 segundos
/// sem esperar 25 segundos.
pub(crate) fn follow_app(
    events: &Receiver<Event>,
    watch: Watch,
    app_ended_at: Option<Duration>,
    clock: &dyn Fn() -> Duration,
    act: &dyn Fn(),
    log: &mut dyn FnMut(&str),
) {
    let mut channel = Channel {
        accepted_at: clock(),
        watch,
        pending: false,
        heard: false,
        ended: false,
    };
    let mut app_ended_at = app_ended_at;
    let mut overdue_since = None;
    let mut reported = false;
    let mut held: Vec<String> = Vec::new();

    while app_ended_at.is_none() {
        let now = clock();
        let mut found = None;
        let wait = if reported {
            // Nada mais a decidir até o app terminar.
            LIMIT
        } else if channel.watch.tick(now) == Verdict::Ok {
            overdue_since = None;
            channel.watch.remaining(now)
        } else {
            // O prazo de tolerância conta daqui, chegue o que chegar: uma
            // enxurrada de linhas inúteis não pode adiá-lo.
            let since = *overdue_since.get_or_insert(now);
            let left = GRACE.saturating_sub(now.saturating_sub(since));
            if left.is_zero() {
                // Um sinal recente pode estar na fila, atrás do que atrasou o
                // Guardian. `now` é de antes da leitura: só se acusa o app pelo
                // que já tinha chegado até ali.
                found = channel.read_queue(events, clock, &mut held);
                if found.is_none() {
                    let hung = channel.watch.tick(now) == Verdict::Hung;
                    if hung {
                        act();
                    }
                    held.drain(..).for_each(|text| log(&text));
                    if hung {
                        let closing = if channel.watch.is_closing() {
                            " ao fechar"
                        } else {
                            ""
                        };
                        let silence = channel.watch.silence(now).as_millis();
                        log(&format!("travado{closing} sem_sinal_ms={silence}"));
                        reported = true;
                    }
                    continue;
                }
            }
            left
        };
        match found.map_or_else(|| events.recv_timeout(wait), Ok) {
            // O que estiver em `held` só é gravado depois da decisão do fim.
            Ok(Event::AppEnded) => app_ended_at = Some(clock()),
            Ok(Event::WaitFailed(error)) => {
                // Sem confirmação do fim, nenhum resultado pode ser afirmado.
                held.drain(..).for_each(|text| log(&text));
                log(&format!(
                    "vigilância interrompida: não dá para esperar o app ({error})"
                ));
                return;
            }
            Ok(event) => channel.receive(event, clock(), log),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                log("vigilância interrompida: nenhuma fonte de eventos");
                return;
            }
        }
    }

    // O app terminou. O último aviso dele ainda pode estar no canal.
    let drain_end = app_ended_at.unwrap_or_else(clock) + DRAIN;
    while !channel.ended {
        let left = drain_end.saturating_sub(clock());
        if left.is_zero() {
            // Acabou a espera, mas o que já está na fila ainda vale.
            channel.read_queue(events, clock, &mut held);
            break;
        }
        match events.recv_timeout(left) {
            Ok(event) => channel.receive(event, clock(), &mut |text| held.push(text.to_owned())),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    act();
    held.iter().for_each(|text| log(text));
    log(match (channel.watch.is_closing(), channel.pending) {
        (true, false) => "fim normal",
        (true, true) => "fim normal, com restauração pendente",
        (false, _) => "saída sem aviso",
    });
}

/// Como acabou a leitura de um lote.
enum Batch {
    /// A fila esvaziou: tudo o que tinha chegado foi lido.
    Emptied,
    /// Leu [`BACKLOG`] mensagens. O que decide pode estar na próxima.
    Full,
    /// O fim do app, ou a falha em esperá-lo. O resto da fila não foi lido.
    Found(Event),
}

/// O que o canal já contou sobre o app.
struct Channel {
    accepted_at: Duration,
    watch: Watch,
    /// O app fechou sem conseguir restaurar (D8).
    pending: bool,
    /// Já chegou algum sinal de vida.
    heard: bool,
    ended: bool,
}

impl Channel {
    /// Lê, sem esperar e sem gravar, tudo o que já está na fila, lote a lote. Só
    /// uma enxurrada que passe de [`FLOOD_LIMIT`] encerra a leitura antes. Para
    /// também no fim do app, ou na falha em esperá-lo, e devolve o evento.
    fn read_queue(
        &mut self,
        events: &Receiver<Event>,
        clock: &dyn Fn() -> Duration,
        held: &mut Vec<String>,
    ) -> Option<Event> {
        let limit = clock() + FLOOD_LIMIT;
        loop {
            match self.catch_up(events, clock, held) {
                Batch::Emptied => return None,
                Batch::Found(event) => return Some(event),
                Batch::Full if clock() >= limit => return None,
                Batch::Full => {}
            }
        }
    }

    /// Um lote de [`Channel::read_queue`].
    fn catch_up(
        &mut self,
        events: &Receiver<Event>,
        clock: &dyn Fn() -> Duration,
        held: &mut Vec<String>,
    ) -> Batch {
        for _ in 0..BACKLOG {
            match events.try_recv() {
                Ok(event @ (Event::AppEnded | Event::WaitFailed(_))) => return Batch::Found(event),
                Ok(event) => self.receive(event, clock(), &mut |text| held.push(text.to_owned())),
                // Vazia, ou vazia e sem mais ninguém que escreva nela.
                Err(_) => return Batch::Emptied,
            }
        }
        Batch::Full
    }

    fn receive(&mut self, event: Event, now: Duration, log: &mut dyn FnMut(&str)) {
        match event {
            Event::Line(line) => match str::from_utf8(&line) {
                Ok(text) => self.line(text, now, log),
                Err(_) => log("ignorado: linha que não é texto"),
            },
            Event::Cut => log("ignorado: mensagem cortada no fim do canal"),
            Event::EndOfChannel => self.ended = true,
            Event::AppEnded | Event::WaitFailed(_) => {}
        }
    }

    fn line(&mut self, text: &str, now: Duration, log: &mut dyn FnMut(&str)) {
        match AppMessage::parse(text) {
            Ok(AppMessage::Alive { at }) if at > now => {
                log("ignorado: sinal de vida com instante no futuro");
            }
            Ok(AppMessage::Alive { at }) => {
                if !self.heard {
                    self.heard = true;
                    let after = at.saturating_sub(self.accepted_at).as_millis();
                    log(&format!("primeiro sinal de vida apos_ms={after}"));
                }
                self.watch.alive(at, now);
            }
            Ok(AppMessage::Closing { restored, at }) => self.closing(restored, at, now, log),
            // Um instante impossível: o aviso vale, o prazo não é renovado.
            Err(LineError::BadClosingInstant { restored }) => {
                self.closing(restored, Duration::MAX, now, log);
            }
            Err(LineError::BadAliveInstant) => {
                log("ignorado: sinal de vida com instante ilegível");
            }
            Ok(AppMessage::Accepted) => log("ignorado: aceito repetido"),
            Err(LineError::Unknown) => {
                let start: String = text.chars().take(40).collect();
                log(&format!("ignorado: linha desconhecida {start:?}"));
            }
        }
    }

    fn closing(&mut self, restored: bool, at: Duration, now: Duration, log: &mut dyn FnMut(&str)) {
        if self.watch.is_closing() {
            log("ignorado: encerrando repetido");
            return;
        }
        self.pending = !restored;
        self.watch.closing(at, now);
        let pending = if restored { "" } else { " pendente" };
        let bad = if at > now {
            ", com instante que não serve"
        } else {
            ""
        };
        log(&format!("encerrando{pending}{bad}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::time::Instant;

    fn s(seconds: f64) -> Duration {
        // Começa longe do zero, como o relógio real.
        Duration::from_secs(1000) + Duration::from_secs_f64(seconds)
    }

    #[test]
    fn watch_hung_at_15s() {
        let watch = Watch::new(s(0.0));
        assert_eq!(watch.tick(s(14.9)), Verdict::Ok);
        assert_eq!(watch.tick(s(15.0)), Verdict::Hung);
    }

    #[test]
    fn delays_do_not_extend_limit() {
        for (ticks, hung_at) in [
            (vec![0, 6, 12, 18], 18),
            (vec![0, 1, 2, 3, 4, 5, 11, 12, 13, 14, 15], 15),
        ] {
            let watch = Watch::new(s(0.0));
            let first_hung = ticks
                .into_iter()
                .find(|&t| watch.tick(s(f64::from(t))) == Verdict::Hung);
            assert_eq!(first_hung, Some(hung_at));
        }
    }

    #[test]
    fn alive_renews_from_its_own_instant() {
        let mut watch = Watch::new(s(0.0));
        watch.alive(s(10.0), s(10.1));
        assert_eq!(watch.tick(s(24.9)), Verdict::Ok);
        assert_eq!(watch.tick(s(25.0)), Verdict::Hung);
    }

    #[test]
    fn old_alive_does_not_renew() {
        let mut watch = Watch::new(s(0.0));
        watch.alive(s(1.0), s(14.0));
        assert_eq!(watch.tick(s(15.9)), Verdict::Ok);
        assert_eq!(watch.tick(s(16.0)), Verdict::Hung);
        // Um sinal mais velho que o último também não puxa o prazo para trás.
        watch.alive(s(0.5), s(14.5));
        assert_eq!(watch.tick(s(15.9)), Verdict::Ok);
    }

    #[test]
    fn future_alive_is_ignored() {
        let mut watch = Watch::new(s(0.0));
        watch.alive(s(10.1), s(10.0));
        assert_eq!(watch.tick(s(15.0)), Verdict::Hung);
    }

    #[test]
    fn closing_counts_from_sending() {
        let mut watch = Watch::new(s(0.0));
        watch.closing(s(1.0), s(5.0));
        assert_eq!(watch.tick(s(15.9)), Verdict::Ok);
        assert_eq!(watch.tick(s(16.0)), Verdict::Hung);

        let mut late = Watch::new(s(0.0));
        late.closing(s(1.0), s(21.0));
        assert_eq!(late.tick(s(21.0)), Verdict::Hung);
    }

    #[test]
    fn repeated_closing_does_not_renew() {
        let mut watch = Watch::new(s(0.0));
        watch.closing(s(1.0), s(1.0));
        watch.closing(s(6.0), s(6.0));
        watch.closing(s(11.0), s(11.0));
        assert_eq!(watch.tick(s(16.0)), Verdict::Hung);
    }

    #[test]
    fn alive_after_closing_is_ignored() {
        let mut watch = Watch::new(s(0.0));
        watch.closing(s(0.0), s(0.0));
        watch.alive(s(10.0), s(10.0));
        assert_eq!(watch.tick(s(14.9)), Verdict::Ok);
        assert_eq!(watch.tick(s(15.0)), Verdict::Hung);
    }

    #[test]
    fn closing_with_a_bad_instant_counts_but_does_not_renew() {
        let mut watch = Watch::new(s(0.0));
        watch.closing(Duration::MAX, s(3.0));
        watch.alive(s(10.0), s(10.0));
        assert_eq!(watch.tick(s(15.0)), Verdict::Hung);
    }

    /// Roda o laço com um relógio que começa em `start` e anda em tempo real.
    /// `feed` roda em outra thread, como o canal de verdade.
    fn follow(
        start: f64,
        queued: Vec<Event>,
        feed: impl FnOnce(mpsc::Sender<Event>) + Send + 'static,
    ) -> Vec<String> {
        let log = follow_timed(start, queued, Duration::ZERO, feed);
        log.into_iter().map(|(_, text)| text).collect()
    }

    /// Igual a [`follow`], com um log em que cada linha demora `log_takes`, e
    /// com o tempo em que cada coisa aconteceu.
    fn follow_timed(
        start: f64,
        queued: Vec<Event>,
        log_takes: Duration,
        feed: impl FnOnce(mpsc::Sender<Event>) + Send + 'static,
    ) -> Vec<(Duration, String)> {
        let (sender, events) = mpsc::channel();
        for event in queued {
            sender.send(event).unwrap();
        }
        let feeder = thread::spawn(move || feed(sender));
        let began = Instant::now();
        let clock = move || s(start) + began.elapsed();
        let log = RefCell::new(Vec::new());
        let note = |text: &str| log.borrow_mut().push((began.elapsed(), text.to_owned()));
        follow_app(
            &events,
            Watch::new(s(0.0)),
            None,
            &clock,
            &|| note("agir"),
            &mut |text| {
                note(text);
                thread::sleep(log_takes);
            },
        );
        feeder.join().unwrap();
        log.into_inner()
    }

    /// Quando `start` aconteceu, e quantas vezes.
    fn when(log: &[(Duration, String)], start: &str) -> (Option<Duration>, usize) {
        let found = log.iter().filter(|(_, text)| text.starts_with(start));
        let times: Vec<_> = found.map(|(at, _)| *at).collect();
        (times.first().copied(), times.len())
    }

    /// Linhas inúteis sem pausa, para que a fila nunca esvazie.
    fn flood(sender: &mpsc::Sender<Event>, during: Duration) {
        let began = Instant::now();
        while began.elapsed() < during && sender.send(line("ruído")).is_ok() {}
    }

    fn line(text: &str) -> Event {
        Event::Line(text.as_bytes().to_vec())
    }

    fn alive(at: f64) -> Event {
        line(AppMessage::Alive { at: s(at) }.to_line().trim_end())
    }

    fn closing(at: f64) -> Event {
        let message = AppMessage::Closing {
            restored: true,
            at: s(at),
        };
        line(message.to_line().trim_end())
    }

    fn end_after(millis: u64) -> impl FnOnce(mpsc::Sender<Event>) {
        move |sender| {
            thread::sleep(Duration::from_millis(millis));
            // O laço pode já ter acabado; o teste confere o log.
            let _ = sender.send(Event::AppEnded);
            let _ = sender.send(Event::EndOfChannel);
        }
    }

    fn count(log: &[String], start: &str) -> usize {
        log.iter().filter(|text| text.starts_with(start)).count()
    }

    #[test]
    fn queued_alive_is_read_first() {
        // O Guardian ficou parado até 25 s; o app continuou gerando sinais.
        let healthy = (1..=12).map(|n| alive(f64::from(n) * 2.0)).collect();
        let log = follow(25.0, healthy, end_after(800));
        assert_eq!(count(&log, "travado"), 0, "{log:?}");

        // O app travou em 5 s: o último sinal é de 4 s.
        let log = follow(25.0, vec![alive(2.0), alive(4.0)], end_after(800));
        assert_eq!(count(&log, "travado"), 1, "{log:?}");
        assert_eq!(count(&log, "saída sem aviso"), 1, "{log:?}");
    }

    #[test]
    fn recent_alive_during_the_last_half_second_counts() {
        let log = follow(15.1, vec![], |sender| {
            thread::sleep(Duration::from_millis(200));
            sender.send(alive(15.0)).unwrap();
            end_after(700)(sender);
        });
        assert_eq!(count(&log, "travado"), 0, "{log:?}");
    }

    #[test]
    fn flood_of_unknown_lines_does_not_hide_the_deadline() {
        let log = follow(14.8, vec![], |sender| {
            let began = Instant::now();
            while began.elapsed() < Duration::from_millis(1500) {
                sender.send(line("ruído")).unwrap();
                thread::sleep(Duration::from_micros(200));
            }
            end_after(0)(sender);
        });
        assert_eq!(count(&log, "travado"), 1);
    }

    #[test]
    fn queue_is_read_again_before_concluding_hung() {
        // C01: gravar o ruído no log demora mais do que a tolerância. O sinal
        // recente já estava na fila: o app não pode ser acusado.
        let queued = vec![line("ruído"), alive(14.9)];
        let log = follow_timed(15.0, queued, Duration::from_millis(600), end_after(1500));
        assert_eq!(when(&log, "travado").0, None, "{log:?}");
        assert_eq!(log.last().unwrap().1, "saída sem aviso", "{log:?}");
    }

    #[test]
    fn nothing_is_logged_between_the_last_reading_and_the_verdict() {
        // A primeira linha é gravada na hora e gasta a tolerância. As outras
        // saem da fila na última leitura e só são gravadas depois de agir.
        let queued = vec![line("um"), line("dois"), line("três")];
        let log = follow_timed(15.0, queued, Duration::from_millis(600), end_after(900));
        let starts: Vec<_> = log.iter().map(|(_, text)| &text[..4]).collect();
        assert_eq!(starts[..5], ["igno", "agir", "igno", "igno", "trav"]);
        assert_eq!(starts.len(), 7, "{log:?}");
    }

    #[test]
    fn app_that_already_ended_is_not_hung() {
        let queued = vec![line("ruído"), Event::AppEnded, Event::EndOfChannel];
        let log = follow_timed(15.0, queued, Duration::from_millis(600), |_| {});
        assert_eq!(when(&log, "travado").1, 0, "{log:?}");
        assert_eq!(log.last().unwrap().1, "saída sem aviso", "{log:?}");
    }

    #[test]
    fn endless_flood_does_not_delay_the_verdict() {
        let log = follow_timed(15.0, vec![], Duration::ZERO, |sender| {
            flood(&sender, Duration::from_millis(1500));
            end_after(0)(sender);
        });
        assert_eq!(when(&log, "travado").1, 1);
        // O momento da decisão. A linha `travado` só sai depois de gravadas as
        // que foram lidas, e gravar mais de 100 mil é trabalho deste teste.
        let acted = when(&log, "agir").0.unwrap();
        assert!(acted < Duration::from_secs(1), "{acted:?}");
    }

    #[test]
    fn reading_after_the_end_stops_at_one_second() {
        // C02: 100 linhas a 20 ms cada passariam de 1 s só para serem gravadas.
        // O aviso estava na fila desde o começo e continua valendo.
        let mut queued = vec![Event::AppEnded];
        queued.extend((0..100).map(|_| line("ruído")));
        queued.push(closing(0.5));
        let log = follow_timed(1.0, queued, Duration::from_millis(20), |sender| {
            thread::sleep(Duration::from_millis(1500));
            drop(sender);
        });
        assert_eq!(log.last().unwrap().1, "fim normal");
        assert_eq!(when(&log, "ignorado").1, 100, "nada some do log");
        let acted = when(&log, "agir").0.unwrap();
        assert!(acted < Duration::from_millis(1300), "{acted:?}");
    }

    #[test]
    fn endless_flood_does_not_extend_the_reading_after_the_end() {
        let log = follow_timed(1.0, vec![Event::AppEnded], Duration::ZERO, |sender| {
            flood(&sender, Duration::from_millis(1500));
        });
        let acted = when(&log, "agir").0.unwrap();
        assert!(acted < Duration::from_millis(1300), "{acted:?}");
    }

    #[test]
    fn closing_already_queued_counts_after_the_second() {
        // O Guardian parou depois de perceber o fim, e o 1 s já passou. O aviso
        // estava na fila, atrás de linhas inúteis: não pode ficar para trás.
        let (sender, events) = mpsc::channel();
        for _ in 0..100 {
            sender.send(line("ruído")).unwrap();
        }
        sender.send(closing(0.5)).unwrap();
        let log = RefCell::new(Vec::new());
        follow_app(
            &events,
            Watch::new(s(0.0)),
            Some(s(1.0)),
            &|| s(4.0),
            &|| {},
            &mut |text| log.borrow_mut().push(text.to_owned()),
        );
        assert_eq!(log.borrow().last().unwrap(), "fim normal");
    }

    /// Uma no fim do primeiro lote, outra alguns lotes depois.
    const BEYOND_ONE_BATCH: [usize; 2] = [10_001, 35_000];

    #[test]
    fn alive_beyond_one_batch_prevents_the_accusation() {
        // O relógio é simulado e não anda sozinho: o teto de tempo não participa.
        for position in BEYOND_ONE_BATCH {
            let (sender, events) = mpsc::channel();
            // A primeira linha é gravada na hora, e gravá-la gasta a tolerância.
            // A última leitura encontra o resto, com o sinal em `position`.
            for _ in 0..position {
                sender.send(line("ruído")).unwrap();
            }
            sender.send(alive(14.9)).unwrap();
            let now = Cell::new(s(15.0));
            let log = RefCell::new(Vec::new());
            follow_app(
                &events,
                Watch::new(s(0.0)),
                None,
                &|| now.get(),
                &|| {},
                &mut |text| {
                    let mut log = log.borrow_mut();
                    log.push(text.to_owned());
                    match log.len() {
                        1 => now.set(s(15.6)),
                        // Só se grava de novo depois da decisão: o app já pode
                        // terminar sem influir nela.
                        2 => end_after(0)(sender.clone()),
                        _ => {}
                    }
                },
            );
            let log = log.into_inner();
            assert_eq!(count(&log, "travado"), 0, "posição {position}");
            assert_eq!(count(&log, "ignorado"), position, "nada some do log");
            assert_eq!(log.last().unwrap(), "saída sem aviso");
        }
    }

    #[test]
    fn closing_beyond_one_batch_is_a_normal_end() {
        for position in BEYOND_ONE_BATCH {
            let (sender, events) = mpsc::channel();
            for _ in 1..position {
                sender.send(line("ruído")).unwrap();
            }
            sender.send(closing(0.5)).unwrap();
            let log = RefCell::new(Vec::new());
            // O app terminou em 1 s, e o Guardian só voltou em 4 s: resta a
            // última leitura.
            follow_app(
                &events,
                Watch::new(s(0.0)),
                Some(s(1.0)),
                &|| s(4.0),
                &|| {},
                &mut |text| log.borrow_mut().push(text.to_owned()),
            );
            let log = log.into_inner();
            assert_eq!(log.last().unwrap(), "fim normal", "posição {position}");
        }
    }

    #[test]
    fn accept_read_late_does_not_add_another_second() {
        // O app já tinha terminado quando o `aceito` foi lido: o 1 s é um só.
        let (sender, events) = mpsc::channel();
        let began = Instant::now();
        sender.send(Event::AppEnded).unwrap();
        let feeder = thread::spawn(move || {
            thread::sleep(Duration::from_millis(700));
            sender.send(line("aceito")).unwrap();
            thread::sleep(Duration::from_millis(1500));
        });
        let ended = wait_for_accept(&events, Duration::from_secs(5)).unwrap();
        let start = platform::awake_time().unwrap();
        let acted = Cell::new(Duration::ZERO);
        follow_app(
            &events,
            Watch::new(start),
            ended,
            &steady_clock(start),
            &|| acted.set(began.elapsed()),
            &mut |_| {},
        );
        feeder.join().unwrap();
        assert!(acted.get() < Duration::from_millis(1300), "{acted:?}");
    }

    #[test]
    fn flood_before_accept_does_not_extend_the_wait() {
        let (sender, events) = mpsc::channel();
        let began = Instant::now();
        // Sem pausa, para que a fila nunca esvazie.
        thread::spawn(move || {
            while began.elapsed() < Duration::from_secs(3) && sender.send(line("ruído")).is_ok() {}
        });
        assert_eq!(wait_for_accept(&events, Duration::from_millis(500)), None);
        assert!(began.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn outcome_depends_only_on_the_closing_notice() {
        let normal = follow(1.0, vec![closing(0.5)], end_after(50));
        assert_eq!(normal.last().unwrap(), "fim normal", "{normal:?}");
        assert_eq!(normal[normal.len() - 2], "agir", "{normal:?}");

        let silent = follow(1.0, vec![alive(0.5)], end_after(50));
        assert_eq!(silent.last().unwrap(), "saída sem aviso", "{silent:?}");

        let pending = line("encerrando pendente 10005000000");
        let pending = follow(1.0, vec![pending], end_after(50));
        assert!(pending.last().unwrap().starts_with("fim normal"));
        assert_eq!(count(&pending, "encerrando pendente"), 1, "{pending:?}");
    }

    #[test]
    fn channel_is_read_to_the_end_after_the_app_ends() {
        // O aviso chega 300 ms depois de percebida a morte: ainda vale.
        let log = follow(1.0, vec![Event::AppEnded], |sender| {
            thread::sleep(Duration::from_millis(300));
            sender.send(closing(0.5)).unwrap();
            sender.send(Event::EndOfChannel).unwrap();
        });
        assert_eq!(log.last().unwrap(), "fim normal", "{log:?}");

        // Um canal que não acaba não prende o Guardian.
        let began = Instant::now();
        let log = follow(1.0, vec![Event::AppEnded], |sender| {
            thread::sleep(Duration::from_millis(1500));
            drop(sender);
        });
        assert_eq!(log.last().unwrap(), "saída sem aviso", "{log:?}");
        assert!(began.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn cut_message_does_not_count() {
        let queued = vec![Event::Cut, Event::EndOfChannel, Event::AppEnded];
        let log = follow(1.0, queued, |_| {});
        assert_eq!(log.last().unwrap(), "saída sem aviso", "{log:?}");
        assert_eq!(count(&log, "ignorado"), 1, "{log:?}");
    }

    #[test]
    fn bad_lines_are_noted_and_do_not_renew() {
        let queued = vec![
            line("vivo 99999999999"),
            line("vivo x"),
            line("vivo -1"),
            line("bom dia"),
            Event::Line(vec![0xff, 0xfe]),
        ];
        let log = follow(15.0, queued, end_after(800));
        assert_eq!(count(&log, "ignorado"), 5, "{log:?}");
        assert_eq!(count(&log, "travado"), 1, "{log:?}");
    }

    #[test]
    fn hung_after_closing_has_its_own_line() {
        let log = follow(16.0, vec![closing(1.0), closing(6.0)], end_after(800));
        assert_eq!(count(&log, "travado ao fechar"), 1, "{log:?}");
        assert_eq!(count(&log, "ignorado"), 1, "{log:?}");
        assert_eq!(log.last().unwrap(), "fim normal", "{log:?}");
    }

    #[test]
    fn unconfirmed_end_is_never_an_outcome() {
        let failed = Event::WaitFailed(io::Error::from_raw_os_error(6));
        let log = follow(1.0, vec![failed], |_| {});
        assert_eq!(count(&log, "fim normal"), 0, "{log:?}");
        assert_eq!(count(&log, "saída sem aviso"), 0, "{log:?}");
        assert_eq!(count(&log, "vigilância interrompida"), 1, "{log:?}");
    }
}
