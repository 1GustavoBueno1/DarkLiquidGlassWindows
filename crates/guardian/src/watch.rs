//! O processo Guardian: a regra dos 15 segundos e o laço que a aplica.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::env;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, BufRead, Read, Write};
use std::process::ExitCode;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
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
#[derive(Debug, Clone)]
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

    /// Quando o último sinal que valeu completa os 15 s.
    fn deadline(&self) -> Duration {
        self.last + LIMIT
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

/// Maior linha aceita no canal, sem contar a quebra. A maior mensagem válida
/// tem 40 bytes. O que passar disso é jogado fora sem ir para a memória.
const MAX_LINE: usize = 128;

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

    // Sem relógio não há prazo.
    let Ok(started_at) = platform::awake_time() else {
        return ExitCode::from(exit::CANNOT_WATCH);
    };
    let at_step = Arc::new(at_step);
    let board = Arc::new(Board::new());
    listen(app, &board, started_at, Arc::clone(&at_step));
    at_step(Step::Ready);
    // Se o app já morreu, a escrita falha e o canal acaba logo em seguida.
    let _ = say(GuardianMessage::Ready);
    if !wait_for_accept(&board, ACCEPT_WAIT) {
        return ExitCode::from(exit::NOT_ACCEPTED);
    }

    // Sem log não há como provar o que o Guardian fez: ele sai sem `ativo`, e o
    // app sabe que não está protegido. Abrir o log também confere o relógio.
    let Ok(mut log) = Log::open(&dirs, pid, started) else {
        return ExitCode::from(exit::CANNOT_WATCH);
    };
    at_step(Step::Active);
    if let Err(error) = say(GuardianMessage::Active) {
        // O app morreu antes de ouvir. A morte dele é tratada normalmente.
        log.write(&format!("ativo não entregue ({error})"));
    }
    follow_app(
        &board,
        &steady_clock(started_at),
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
/// Elas não decidem nada: só anotam no quadro, que a thread principal olha.
fn listen(
    app: Process,
    board: &Arc<Board>,
    started_at: Duration,
    at_step: Arc<impl Fn(Step) + Send + Sync + 'static>,
) {
    let notes = Arc::clone(board);
    thread::spawn(move || {
        let ended = app.wait(None);
        let now = steady_clock(started_at)();
        notes.app_ended(ended.map(|_| now));
    });
    let notes = Arc::clone(board);
    thread::spawn(move || {
        let clock = steady_clock(started_at);
        read_channel(io::stdin().lock(), &notes, &clock, &|| at_step(Step::Read));
    });
}

/// Corpo da thread leitora: lê até o fim do canal, uma linha por vez. Cada
/// linha é entendida antes de travar o quadro, para que uma enxurrada não
/// impeça a thread principal de olhá-lo.
fn read_channel(
    mut input: impl BufRead,
    board: &Board,
    clock: &dyn Fn() -> Duration,
    before_read: &dyn Fn(),
) {
    // Um byte a mais: a quebra de uma linha cheia, ou a prova de que não coube.
    const ROOM: u64 = MAX_LINE as u64 + 1;
    let mut line = Vec::new();
    loop {
        before_read();
        line.clear();
        match input.by_ref().take(ROOM).read_until(b'\n', &mut line) {
            Ok(_) if line.pop_if(|last| *last == b'\n').is_some() => match str::from_utf8(&line) {
                Ok(text) => {
                    let message = AppMessage::parse(text);
                    let now = clock();
                    board.note(|notes| notes.message(message, now));
                }
                Err(_) => board.note(|notes| notes.ignore("linha que não é texto")),
            },
            Ok(_) if line.len() > MAX_LINE => {
                // Contada já: a quebra que falta pode nunca chegar.
                board.note(|notes| notes.ignore("linha com mais de 128 bytes"));
                // Uma falha aqui também é o fim: não se sabe onde a linha acaba,
                // e o que viesse depois poderia passar por uma mensagem.
                if input.skip_until(b'\n').is_err() {
                    board.note(Notes::end_channel);
                    return;
                }
            }
            Ok(_) if !line.is_empty() => {
                board.note(|notes| notes.ignore("mensagem cortada no fim do canal"));
            }
            // Um erro de leitura não tem volta: vale como fim do canal.
            _ => {
                board.note(Notes::end_channel);
                return;
            }
        }
    }
}

/// `println!` derrubaria o processo se o app já tivesse morrido; aqui a falha
/// é devolvida.
fn say(message: GuardianMessage) -> io::Result<()> {
    let mut output = io::stdout().lock();
    output.write_all(message.to_line().as_bytes())?;
    output.flush()
}

/// Espera `aceito` sem gravar nada. `false`: o Guardian não tem autoridade e
/// deve sair.
fn wait_for_accept(board: &Board, wait: Duration) -> bool {
    let deadline = Deadline::after(wait);
    loop {
        let seen = board.look();
        if seen.wait_failed.is_some() {
            return false;
        }
        if seen.accepted_at.is_some() {
            return true;
        }
        // Um `aceito` escrito antes da morte ainda está no canal. O 1 s conta do
        // fim do app e continua o mesmo depois do `aceito`.
        let left = match (seen.app_ended_at, platform::awake_time()) {
            (None, _) => deadline.left(),
            (Some(ended_at), Ok(now)) => (ended_at + DRAIN).saturating_sub(now),
            (Some(_), Err(_)) => Duration::ZERO,
        };
        if seen.channel_ended || left.is_zero() {
            return false;
        }
        board.wait(&seen, left);
    }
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

/// O que se sabe do app, escrito pelas duas threads de [`listen`] e olhado pela
/// principal. O tamanho é fixo: um sinal novo substitui o anterior, e o que não
/// serve só soma em um total. Por isso não há fila a ler antes de decidir, e uma
/// enxurrada fica no canal, que guarda até 64 KB e segura quem escreve.
struct Board {
    notes: Mutex<Notes>,
    /// Avisa só o que a thread principal precisa saber na hora.
    changed: Condvar,
}

#[derive(Debug, Clone)]
struct Notes {
    /// Muda a cada aviso, para nenhum se perder entre olhar e dormir.
    version: u64,
    /// Quando `aceito` foi lido. Antes dele, nenhuma mensagem vale.
    accepted_at: Option<Duration>,
    /// Começa a valer em `aceito`. Guarda só o sinal mais novo.
    watch: Watch,
    /// O instante do primeiro sinal, para medir a abertura (D5).
    first_alive: Option<Duration>,
    closing: Option<Closing>,
    /// O que foi ignorado: motivo e total.
    ignored: BTreeMap<&'static str, u64>,
    channel_ended: bool,
    app_ended_at: Option<Duration>,
    /// Não dá para esperar o fim do app.
    wait_failed: Option<String>,
}

/// O primeiro `encerrando`; os outros só são contados.
#[derive(Debug, Clone, Copy)]
struct Closing {
    /// Falso se o app fechou sem conseguir restaurar (D8).
    restored: bool,
    /// O aviso vale mesmo quando o instante dele não serve.
    good_instant: bool,
}

impl Board {
    fn new() -> Self {
        Self {
            notes: Mutex::new(Notes {
                version: 0,
                accepted_at: None,
                watch: Watch::new(Duration::ZERO),
                first_alive: None,
                closing: None,
                ignored: BTreeMap::new(),
                channel_ended: false,
                app_ended_at: None,
                wait_failed: None,
            }),
            changed: Condvar::new(),
        }
    }

    /// Uma cópia, para decidir e gravar no log sem segurar o quadro.
    fn look(&self) -> Notes {
        self.hold().clone()
    }

    /// Dorme até haver um aviso posterior a `seen`, ou por `wait`.
    fn wait(&self, seen: &Notes, wait: Duration) {
        let same = |notes: &mut Notes| notes.version == seen.version;
        drop(self.changed.wait_timeout_while(self.hold(), wait, same));
    }

    /// `change` devolve se a thread principal precisa ser avisada.
    fn note(&self, change: impl FnOnce(&mut Notes) -> bool) {
        let mut notes = self.hold();
        if change(&mut notes) {
            notes.version += 1;
            drop(notes);
            self.changed.notify_one();
        }
    }

    fn app_ended(&self, ended: io::Result<Duration>) {
        self.note(|notes| {
            match ended {
                Ok(at) => notes.app_ended_at = Some(at),
                Err(error) => notes.wait_failed = Some(error.to_string()),
            }
            true
        });
    }

    /// Nenhuma anotação fica pela metade, então um pânico em outra thread não
    /// impede de usar o quadro.
    fn hold(&self) -> MutexGuard<'_, Notes> {
        self.notes.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// As anotações da leitora, na ordem do canal. Cada uma devolve se é um aviso.
impl Notes {
    fn message(&mut self, message: Result<AppMessage, LineError>, now: Duration) -> bool {
        if self.accepted_at.is_none() {
            if message != Ok(AppMessage::Accepted) {
                return self.ignore("mensagem antes de aceito");
            }
            self.accepted_at = Some(now);
            self.watch = Watch::new(now);
            return true;
        }
        match message {
            Ok(AppMessage::Alive { at }) => self.alive(at, now),
            Ok(AppMessage::Closing { restored, at }) => self.closing(restored, at, now),
            // Um instante impossível: o aviso vale, o prazo não é renovado.
            Err(LineError::BadClosingInstant { restored }) => {
                self.closing(restored, Duration::MAX, now)
            }
            Err(LineError::BadAliveInstant) => self.ignore("sinal de vida com instante ilegível"),
            Ok(AppMessage::Accepted) => self.ignore("aceito repetido"),
            Err(LineError::Unknown) => self.ignore("linha desconhecida"),
        }
    }

    fn alive(&mut self, at: Duration, now: Duration) -> bool {
        if self.watch.is_closing() {
            return self.ignore("sinal de vida depois de encerrando");
        }
        if at > now {
            return self.ignore("sinal de vida com instante no futuro");
        }
        self.watch.alive(at, now);
        let first = self.first_alive.is_none();
        self.first_alive.get_or_insert(at);
        first
    }

    fn closing(&mut self, restored: bool, at: Duration, now: Duration) -> bool {
        if self.watch.is_closing() {
            return self.ignore("encerrando repetido");
        }
        self.watch.closing(at, now);
        self.closing = Some(Closing {
            restored,
            good_instant: at <= now,
        });
        true
    }

    fn ignore(&mut self, why: &'static str) -> bool {
        *self.ignored.entry(why).or_default() += 1;
        false
    }

    fn end_channel(&mut self) -> bool {
        self.channel_ended = true;
        true
    }
}

/// O que ainda não foi para o log.
struct Reporter<'a> {
    log: &'a mut dyn FnMut(&str),
    first_alive: bool,
    closing: bool,
}

impl Reporter<'_> {
    /// O primeiro sinal e o fechamento, uma vez cada.
    fn news(&mut self, seen: &Notes) {
        if let (Some(at), Some(accepted_at), false) =
            (seen.first_alive, seen.accepted_at, self.first_alive)
        {
            self.first_alive = true;
            let after = at.saturating_sub(accepted_at).as_millis();
            (self.log)(&format!("primeiro sinal de vida apos_ms={after}"));
        }
        if let (Some(closing), false) = (seen.closing, self.closing) {
            self.closing = true;
            let pending = if closing.restored { "" } else { " pendente" };
            let bad = if closing.good_instant {
                ""
            } else {
                ", com instante que não serve"
            };
            (self.log)(&format!("encerrando{pending}{bad}"));
        }
    }

    /// Uma conclusão, depois das novidades e dos totais até ali.
    fn conclude(&mut self, seen: &Notes, text: &str) {
        self.news(seen);
        for (why, total) in &seen.ignored {
            (self.log)(&format!("ignorado: {why}, total={total}"));
        }
        (self.log)(text);
    }
}

/// Vigia até o app terminar e anota o que aconteceu.
///
/// Cada decisão sai de um olhar só no quadro, e nada é gravado entre olhar e
/// agir: gravar no log pode demorar.
///
/// `clock`, `act` e `log` vêm de fora para que os testes simulem 25 segundos
/// sem esperar 25 segundos.
fn follow_app(
    board: &Board,
    clock: &dyn Fn() -> Duration,
    act: &dyn Fn(),
    log: &mut dyn FnMut(&str),
) {
    let mut report = Reporter {
        log,
        first_alive: false,
        closing: false,
    };
    let mut noticed_at = None;
    let mut reported = false;

    let app_ended_at = loop {
        // De antes de olhar: só se acusa o app pelo que já tinha chegado.
        let now = clock();
        let seen = board.look();
        if let Some(ended_at) = seen.app_ended_at {
            break ended_at;
        }
        if let Some(error) = &seen.wait_failed {
            // Sem confirmação do fim, nenhum resultado pode ser afirmado.
            let text = format!("vigilância interrompida: não dá para esperar o app ({error})");
            report.conclude(&seen, &text);
            return;
        }

        let until = if reported {
            // Nada mais a decidir até o app terminar.
            now + LIMIT
        } else if seen.watch.tick(now) == Verdict::Ok {
            noticed_at = None;
            seen.watch.deadline()
        } else {
            // A tolerância conta de quando se percebeu o atraso, para dar tempo
            // à leitora se foi o Guardian que ficou parado. Um sinal que chegue
            // nesse meio tempo dá ao app os 500 ms a partir do prazo dele.
            let noticed_at = *noticed_at.get_or_insert(now);
            seen.watch.deadline().max(noticed_at) + GRACE
        };
        if now >= until {
            act();
            let closing = if seen.watch.is_closing() {
                " ao fechar"
            } else {
                ""
            };
            let silence = seen.watch.silence(now).as_millis();
            report.conclude(&seen, &format!("travado{closing} sem_sinal_ms={silence}"));
            reported = true;
            continue;
        }
        report.news(&seen);
        // O relógio é lido de novo: gravar as novidades pode ter demorado.
        board.wait(&seen, until.saturating_sub(clock()));
    };

    // O app terminou, e só ele escreve no canal: o que falta ler cabe no canal,
    // e depois vem o fim. O 1 s é só para uma leitora parada.
    let drain_end = app_ended_at + DRAIN;
    let seen = loop {
        let now = clock();
        let seen = board.look();
        if seen.channel_ended || now >= drain_end {
            break seen;
        }
        board.wait(&seen, drain_end.saturating_sub(now));
    };
    act();
    let outcome = match seen.closing {
        Some(Closing { restored: true, .. }) => "fim normal",
        Some(_) => "fim normal, com restauração pendente",
        None => "saída sem aviso",
    };
    report.conclude(&seen, outcome);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::io::{BufReader, PipeWriter};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;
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

    /// O que um teste faz acontecer, na ordem em que o app faria.
    enum Event {
        Line(Vec<u8>),
        /// Um aviso de fechamento sem a quebra de linha.
        Cut,
        EndOfChannel,
        AppEnded,
        WaitFailed(io::Error),
    }

    type Clock = Arc<dyn Fn() -> Duration + Send + Sync>;

    /// O lado do app: um canal de verdade do Windows, lido em outra thread pela
    /// mesma função do Guardian. Soltá-lo fecha o canal.
    struct App {
        pipe: RefCell<Option<PipeWriter>>,
        lines: Cell<usize>,
        reads: Arc<AtomicUsize>,
        board: Arc<Board>,
        clock: Clock,
    }

    impl App {
        fn before_accept(clock: Clock) -> Self {
            let (input, pipe) = io::pipe().unwrap();
            let board = Arc::new(Board::new());
            let reads = Arc::new(AtomicUsize::new(0));
            let app = Self {
                pipe: RefCell::new(Some(pipe)),
                lines: Cell::new(0),
                reads: Arc::clone(&reads),
                board: Arc::clone(&board),
                clock: Arc::clone(&clock),
            };
            thread::spawn(move || {
                read_channel(BufReader::new(input), &board, &*clock, &|| {
                    reads.fetch_add(1, Ordering::SeqCst);
                });
            });
            app
        }

        /// Com `aceito` lido em 0 s.
        fn accepted(clock: Clock) -> Self {
            let app = Self::before_accept(clock);
            app.board
                .note(|notes| notes.message(Ok(AppMessage::Accepted), s(0.0)));
            app
        }

        fn write(&self, bytes: &[u8]) -> io::Result<()> {
            let pipe = self.pipe.borrow();
            let mut pipe = pipe.as_ref().ok_or(io::ErrorKind::BrokenPipe)?;
            pipe.write_all(bytes)?;
            let lines = bytes.iter().filter(|byte| **byte == b'\n').count();
            self.lines.set(self.lines.get() + lines);
            Ok(())
        }

        fn send(&self, event: Event) -> io::Result<()> {
            match event {
                Event::Line(mut line) => {
                    line.push(b'\n');
                    self.write(&line)?;
                }
                Event::Cut => self.write(b"encerrando 10005000000")?,
                Event::EndOfChannel => drop(self.pipe.take()),
                Event::AppEnded => self.board.app_ended(Ok((self.clock)())),
                Event::WaitFailed(error) => self.board.app_ended(Err(error)),
            }
            Ok(())
        }

        fn noise(&self, lines: usize) {
            self.write("ruído\n".repeat(lines).as_bytes()).unwrap();
        }

        /// Espera a leitora anotar todas as linhas: a leitura seguinte à última
        /// já começou.
        fn settle(&self) {
            let began = Instant::now();
            while self.reads.load(Ordering::SeqCst) <= self.lines.get() {
                assert!(began.elapsed() < Duration::from_secs(20), "leitora parada");
                thread::sleep(Duration::from_millis(1));
            }
        }
    }

    impl Drop for App {
        /// Um pânico na thread que faz o papel do app também é o fim dele. Sem
        /// este aviso, o laço esperaria para sempre e esconderia a falha.
        fn drop(&mut self) {
            if thread::panicking() {
                self.board.app_ended(Ok((self.clock)()));
            }
        }
    }

    /// Roda o laço com um relógio que começa em `start` e anda em tempo real.
    /// `queued` já foi lido; `feed` roda em outra thread, como o app.
    fn follow(
        start: f64,
        queued: Vec<Event>,
        feed: impl FnOnce(App) + Send + 'static,
    ) -> Vec<String> {
        texts(follow_timed(start, queued, Duration::ZERO, feed))
    }

    fn texts(log: Vec<(Duration, String)>) -> Vec<String> {
        log.into_iter().map(|(_, text)| text).collect()
    }

    /// Igual a [`follow`], com um log em que cada linha demora `log_takes`, e
    /// com o tempo em que cada coisa aconteceu.
    fn follow_timed(
        start: f64,
        queued: Vec<Event>,
        log_takes: Duration,
        feed: impl FnOnce(App) + Send + 'static,
    ) -> Vec<(Duration, String)> {
        let began = Instant::now();
        let clock: Clock = Arc::new(move || s(start) + began.elapsed());
        let app = App::accepted(Arc::clone(&clock));
        for event in queued {
            app.send(event).unwrap();
        }
        app.settle();
        let board = Arc::clone(&app.board);
        let feeder = thread::spawn(move || feed(app));
        let log = RefCell::new(Vec::new());
        let note = |text: &str| log.borrow_mut().push((began.elapsed(), text.to_owned()));
        follow_app(&board, &*clock, &|| note("agir"), &mut |text| {
            note(text);
            thread::sleep(log_takes);
        });
        feeder.join().unwrap();
        log.into_inner()
    }

    /// Roda o laço com um relógio parado em `at`, ou movido pelo teste.
    fn follow_at(board: &Board, clock: &Clock) -> Vec<String> {
        let log = RefCell::new(Vec::new());
        let note = |text: &str| log.borrow_mut().push(text.to_owned());
        follow_app(board, &**clock, &|| note("agir"), &mut |text| note(text));
        log.into_inner()
    }

    /// Os totais gravados com o resultado final, sem o prefixo.
    fn totals(log: &[String]) -> Vec<&str> {
        let last_act = log.iter().rposition(|text| text == "agir").unwrap();
        let last = log[last_act..].iter();
        last.filter_map(|text| text.strip_prefix("ignorado: "))
            .collect()
    }

    /// Quando `start` aconteceu, e quantas vezes.
    fn when(log: &[(Duration, String)], start: &str) -> (Option<Duration>, usize) {
        let found = log.iter().filter(|(_, text)| text.starts_with(start));
        let times: Vec<_> = found.map(|(at, _)| *at).collect();
        (times.first().copied(), times.len())
    }

    /// Linhas inúteis sem pausa, para que o canal nunca esvazie.
    fn flood(app: &App, during: Duration) {
        let began = Instant::now();
        while began.elapsed() < during {
            app.noise(500);
        }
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

    fn end_after(millis: u64) -> impl FnOnce(App) {
        move |app| {
            thread::sleep(Duration::from_millis(millis));
            app.send(Event::AppEnded).unwrap();
            app.send(Event::EndOfChannel).unwrap();
        }
    }

    fn count(log: &[String], start: &str) -> usize {
        log.iter().filter(|text| text.starts_with(start)).count()
    }

    #[test]
    fn queued_alive_is_read_first() {
        // O Guardian ficou parado até 25 s; o app continuou gerando sinais, que
        // estão no canal. A leitora acorda 100 ms depois da thread principal.
        let wake = |signals: Vec<Event>| {
            follow(25.0, vec![], |app| {
                thread::sleep(Duration::from_millis(100));
                for signal in signals {
                    app.send(signal).unwrap();
                }
                end_after(700)(app);
            })
        };
        let log = wake((1..=12).map(|n| alive(f64::from(n) * 2.0)).collect());
        assert_eq!(count(&log, "travado"), 0, "{log:?}");

        // O app travou em 5 s: o último sinal é de 4 s.
        let log = wake(vec![alive(2.0), alive(4.0)]);
        assert_eq!(count(&log, "travado"), 1, "{log:?}");
        assert_eq!(count(&log, "saída sem aviso"), 1, "{log:?}");
    }

    #[test]
    fn recent_alive_during_the_last_half_second_counts() {
        let log = follow(15.1, vec![], |app| {
            thread::sleep(Duration::from_millis(200));
            app.send(alive(15.0)).unwrap();
            end_after(700)(app);
        });
        assert_eq!(count(&log, "travado"), 0, "{log:?}");
    }

    #[test]
    fn signal_during_the_tolerance_gets_its_own_half_second() {
        // Atraso percebido em 15,2 s. O sinal de 0,5 s chega depois e vence em
        // 15,5 s: a acusação é em 16 s, não em 15,7 s. O primeiro sinal já foi
        // visto, então a chegada do segundo não acorda a thread principal.
        let began = Instant::now();
        let clock: Clock = Arc::new(move || s(15.2) + began.elapsed());
        let app = App::accepted(Arc::clone(&clock));
        app.send(alive(0.1)).unwrap();
        app.settle();
        let board = Arc::clone(&app.board);
        let (log, lines) = mpsc::channel();
        thread::spawn(move || {
            // Só falha se o teste já tiver falhado.
            let note = |text: &str| drop(log.send((began.elapsed(), text.to_owned())));
            follow_app(&board, &*clock, &|| note("agir"), &mut |text| note(text));
        });

        // Gravado depois do primeiro olhar: a tolerância já começou.
        let first = lines.recv().unwrap().1;
        assert!(first.starts_with("primeiro sinal"), "{first}");
        app.send(alive(0.5)).unwrap();
        app.settle();
        // E ainda não acabou: ela vai pelo menos até 15,7 s.
        assert_eq!(app.board.look().watch.last, s(0.5));
        let noted = (app.clock)();
        assert!(noted < s(15.7), "lido só em {noted:?}");

        end_after(1500)(app);
        let log: Vec<_> = lines.iter().collect();
        assert_eq!(when(&log, "travado").1, 1, "{log:?}");
        let acted = when(&log, "agir").0.unwrap();
        assert!(acted >= Duration::from_millis(800), "{acted:?}");
        assert!(acted < Duration::from_millis(1300), "{acted:?}");
        // O silêncio conta do sinal de 0,5 s; do de 0,1 s, daria 400 ms a mais.
        let silence = log
            .iter()
            .find_map(|(_, text)| text.strip_prefix("travado sem_sinal_ms="));
        let silence = Duration::from_millis(silence.unwrap().parse().unwrap());
        assert!(silence <= s(15.2) + acted - s(0.5), "{log:?}");
    }

    #[test]
    fn future_alive_does_not_hide_the_next_ones() {
        // Guardado, o sinal de 100 s seria o mais novo, e o app nunca travaria.
        // O de 0,2 s conta: a acusação é em 15,7 s.
        let queued = vec![alive(100.0), alive(0.2)];
        let log = follow_timed(15.0, queued, Duration::ZERO, end_after(1500));
        assert_eq!(when(&log, "travado").1, 1, "{log:?}");
        let acted = when(&log, "agir").0.unwrap();
        assert!(acted >= Duration::from_millis(700), "{acted:?}");
        assert!(acted < Duration::from_millis(1300), "{acted:?}");
        assert_eq!(
            totals(&texts(log)),
            ["sinal de vida com instante no futuro, total=1"]
        );
    }

    #[test]
    fn older_alive_does_not_replace_the_newest() {
        // Se o de 0,2 s substituísse o de 14,9 s, a acusação viria em 15,7 s.
        let queued = vec![alive(14.9), alive(0.2)];
        let log = follow(15.0, queued, end_after(1200));
        assert_eq!(count(&log, "travado"), 0, "{log:?}");
    }

    #[test]
    fn first_alive_is_kept_apart_from_the_newest() {
        let log = follow(1.0, vec![alive(0.4), alive(0.9)], end_after(50));
        assert_eq!(count(&log, "primeiro sinal de vida apos_ms=400"), 1);
        assert_eq!(count(&log, "primeiro sinal"), 1, "{log:?}");
    }

    #[test]
    fn alive_read_after_closing_does_not_renew() {
        let queued = vec![closing(0.5), alive(14.9)];
        let log = follow(15.6, queued, end_after(800));
        assert_eq!(count(&log, "travado ao fechar"), 1, "{log:?}");
        assert_eq!(
            totals(&log),
            ["sinal de vida depois de encerrando, total=1"]
        );
    }

    #[test]
    fn messages_before_accept_do_not_count() {
        let clock: Clock = Arc::new(|| s(1.0));
        let app = App::before_accept(Arc::clone(&clock));
        app.send(alive(0.5)).unwrap();
        app.send(closing(0.5)).unwrap();
        app.settle();
        assert!(app.board.look().accepted_at.is_none());
        app.send(line("aceito")).unwrap();
        app.settle();
        assert!(wait_for_accept(&app.board, Duration::from_secs(5)));
        app.send(Event::AppEnded).unwrap();
        app.send(Event::EndOfChannel).unwrap();
        let log = follow_at(&app.board, &clock);
        assert_eq!(log.last().unwrap(), "saída sem aviso", "{log:?}");
        assert_eq!(count(&log, "primeiro sinal"), 0, "{log:?}");
        assert_eq!(totals(&log), ["mensagem antes de aceito, total=2"]);
    }

    #[test]
    fn flood_of_unknown_lines_does_not_hide_the_deadline() {
        let log = follow(14.8, vec![], |app| {
            let began = Instant::now();
            while began.elapsed() < Duration::from_millis(1500) {
                app.send(line("ruído")).unwrap();
                thread::sleep(Duration::from_micros(200));
            }
            end_after(0)(app);
        });
        assert_eq!(count(&log, "travado"), 1);
    }

    #[test]
    fn alive_inside_a_flood_counts() {
        let log = follow(15.0, vec![], |app| {
            flood(&app, Duration::from_millis(200));
            app.send(alive(15.1)).unwrap();
            flood(&app, Duration::from_millis(1300));
            end_after(0)(app);
        });
        assert_eq!(count(&log, "travado"), 0, "{log:?}");
    }

    #[test]
    fn board_is_seen_again_before_concluding_hung() {
        // C01: gravar o primeiro sinal no log demora mais do que a tolerância. O
        // sinal recente chega enquanto isso: o app não pode ser acusado.
        let queued = vec![alive(0.1)];
        let log = follow_timed(15.2, queued, Duration::from_millis(600), |app| {
            thread::sleep(Duration::from_millis(300));
            app.send(alive(15.0)).unwrap();
            end_after(1200)(app);
        });
        assert_eq!(when(&log, "travado").0, None, "{log:?}");
        assert_eq!(log.last().unwrap().1, "saída sem aviso", "{log:?}");
    }

    #[test]
    fn nothing_is_logged_between_the_last_look_and_acting() {
        // Gravar o primeiro sinal gasta a tolerância. O fechamento e o ruído
        // chegam nesse meio tempo, e só são gravados depois de agir.
        let queued = vec![alive(0.1)];
        let log = follow_timed(15.2, queued, Duration::from_millis(600), |app| {
            thread::sleep(Duration::from_millis(100));
            app.send(closing(0.2)).unwrap();
            app.noise(3);
            end_after(600)(app);
        });
        let log = texts(log);
        let starts: Vec<_> = log.iter().map(|text| &text[..4]).collect();
        assert_eq!(starts[..5], ["prim", "agir", "ence", "igno", "trav"]);
        assert_eq!(starts[5..], ["agir", "igno", "fim "], "{log:?}");
        assert_eq!(totals(&log), ["linha desconhecida, total=3"]);
    }

    #[test]
    fn app_that_already_ended_is_not_hung() {
        // O app termina enquanto o Guardian grava. Quando ele volta, a
        // tolerância já acabou, mas não há mais quem acusar.
        let queued = vec![alive(0.1), line("ruído")];
        let log = follow_timed(15.2, queued, Duration::from_millis(600), end_after(300));
        assert_eq!(when(&log, "travado").1, 0, "{log:?}");
        assert_eq!(log.last().unwrap().1, "saída sem aviso", "{log:?}");
    }

    #[test]
    fn endless_flood_does_not_delay_the_verdict() {
        let log = follow_timed(15.0, vec![], Duration::ZERO, |app| {
            flood(&app, Duration::from_millis(1500));
            end_after(0)(app);
        });
        assert_eq!(when(&log, "travado").1, 1);
        let acted = when(&log, "agir").0.unwrap();
        assert!(acted < Duration::from_secs(1), "{acted:?}");
    }

    #[test]
    fn long_line_is_discarded_up_to_its_end() {
        // Depois dos 129 primeiros bytes vem um aviso válido, que ainda faz
        // parte da linha. Com 128 bytes, a linha é só desconhecida.
        let mut tricky = vec![b'x'; 129];
        tricky.extend(b"encerrando 10005000000");
        let long = Event::Line(vec![b'x'; 1_000_000]);
        let fits = Event::Line(vec![b'x'; 128]);
        let queued = vec![Event::Line(tricky), long, fits, alive(14.9)];
        let log = follow(15.0, queued, end_after(800));
        assert_eq!(count(&log, "travado"), 0, "a leitura não continuou");
        assert_eq!(log.last().unwrap(), "saída sem aviso", "{log:?}");
        assert_eq!(
            totals(&log),
            [
                "linha com mais de 128 bytes, total=2",
                "linha desconhecida, total=1"
            ]
        );
    }

    /// Falha na primeira leitura; nas outras, não tem mais nada.
    struct FailOnce(bool);

    impl Read for FailOnce {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            if std::mem::replace(&mut self.0, false) {
                Err(io::Error::other("falha simulada"))
            } else {
                Ok(0)
            }
        }
    }

    #[test]
    fn failure_inside_a_long_line_ends_the_channel() {
        // A falha vem no meio do que está sendo jogado fora. Depois dela, a
        // linha longa acaba e vem um sinal inteiro e recente, que não vale mais.
        let long = [b'x'; 200];
        let rest = format!("\n{}", AppMessage::Alive { at: s(14.9) }.to_line());
        let input = long.chain(FailOnce(true)).chain(rest.as_bytes());
        let board = Board::new();
        board.note(|notes| notes.message(Ok(AppMessage::Accepted), s(0.0)));
        read_channel(BufReader::new(input), &board, &|| s(15.0), &|| {});

        let seen = board.look();
        assert_eq!(seen.watch.tick(s(15.0)), Verdict::Hung, "{seen:?}");
        assert!(seen.channel_ended, "{seen:?}");
        let long_line = BTreeMap::from([("linha com mais de 128 bytes", 1)]);
        assert_eq!(seen.ignored, long_line, "nada mais foi lido");
    }

    #[test]
    fn endless_line_is_counted_and_does_not_delay_the_verdict() {
        let log = follow_timed(15.0, vec![], Duration::ZERO, |app| {
            let began = Instant::now();
            while began.elapsed() < Duration::from_millis(1500) {
                app.write(&[b'x'; 4096]).unwrap();
            }
            end_after(0)(app);
        });
        let acted = when(&log, "agir").0.unwrap();
        assert!(acted < Duration::from_secs(1), "{acted:?}");
        let log = texts(log);
        let hung = log.iter().position(|text| text.starts_with("travado"));
        assert_eq!(
            log[hung.unwrap() - 1],
            "ignorado: linha com mais de 128 bytes, total=1"
        );
    }

    #[test]
    fn reading_after_the_end_stops_at_one_second() {
        // C02: o canal continua aberto depois do fim do app. O aviso estava lá
        // desde o começo e continua valendo.
        let mut queued = vec![Event::AppEnded];
        queued.extend((0..100).map(|_| line("ruído")));
        queued.push(closing(0.5));
        let log = follow_timed(1.0, queued, Duration::from_millis(20), |app| {
            thread::sleep(Duration::from_millis(1500));
            drop(app);
        });
        assert_eq!(log.last().unwrap().1, "fim normal");
        let acted = when(&log, "agir").0.unwrap();
        // O canal só fecha em 1,5 s: até 1 s, ainda poderia chegar algo.
        assert!(acted >= Duration::from_secs(1), "{acted:?}");
        assert!(acted < Duration::from_millis(1300), "{acted:?}");
        assert_eq!(totals(&texts(log)), ["linha desconhecida, total=100"]);
    }

    #[test]
    fn endless_flood_does_not_extend_the_reading_after_the_end() {
        let log = follow_timed(1.0, vec![Event::AppEnded], Duration::ZERO, |app| {
            flood(&app, Duration::from_millis(1500));
        });
        let acted = when(&log, "agir").0.unwrap();
        assert!(acted < Duration::from_millis(1300), "{acted:?}");
    }

    #[test]
    fn closing_already_queued_counts_after_the_second() {
        // O Guardian parou depois de perceber o fim, e o 1 s já passou. O aviso
        // veio atrás de linhas inúteis: não pode ficar para trás.
        assert_eq!(late_look_at_closing(100).last().unwrap(), "fim normal");
    }

    /// O app avisou atrás de `noise` linhas inúteis e terminou em 1 s, com o
    /// canal ainda aberto. O Guardian só olha em 4 s.
    fn late_look_at_closing(noise: usize) -> Vec<String> {
        let app = App::accepted(Arc::new(|| s(1.0)));
        app.noise(noise);
        app.send(closing(0.5)).unwrap();
        app.settle();
        app.send(Event::AppEnded).unwrap();
        follow_at(&app.board, &(Arc::new(|| s(4.0)) as Clock))
    }

    /// As mesmas posições que derrubavam a antiga leitura em lotes.
    const BEHIND_MUCH_NOISE: [usize; 2] = [10_001, 35_000];

    #[test]
    fn alive_behind_much_noise_prevents_the_accusation() {
        for noise in BEHIND_MUCH_NOISE {
            // O relógio é simulado: só anda quando o teste manda.
            let millis = Arc::new(AtomicUsize::new(15_000));
            let hand = Arc::clone(&millis);
            let clock: Clock = Arc::new(move || s(hand.load(Ordering::SeqCst) as f64 / 1000.0));
            let app = App::accepted(Arc::clone(&clock));
            let board = Arc::clone(&app.board);
            let feeder = thread::spawn(move || {
                app.noise(noise);
                app.send(alive(14.9)).unwrap();
                app.settle();
                // Olhado antes de o relógio andar, e conferido só no fim.
                let newest = app.board.look().watch.last;
                millis.store(15_600, Ordering::SeqCst);
                // Tempo de sobra para o laço olhar de novo e decidir.
                end_after(700)(app);
                newest
            });
            let log = follow_at(&board, &clock);
            let newest = feeder.join().unwrap();
            assert_eq!(newest, s(14.9), "{noise}: o sinal não estava no quadro");
            assert_eq!(count(&log, "travado"), 0, "{noise}: {log:?}");
            assert_eq!(
                totals(&log),
                [format!("linha desconhecida, total={noise}")],
                "nada some do total"
            );
            assert_eq!(log.last().unwrap(), "saída sem aviso");
        }
    }

    #[test]
    fn closing_behind_much_noise_is_a_normal_end() {
        for noise in BEHIND_MUCH_NOISE {
            let log = late_look_at_closing(noise);
            assert_eq!(log.last().unwrap(), "fim normal", "{noise}: {log:?}");
            assert_eq!(
                totals(&log),
                [format!("linha desconhecida, total={noise}")],
                "nada some do total"
            );
        }
    }

    fn awake() -> Clock {
        Arc::new(|| platform::awake_time().unwrap())
    }

    #[test]
    fn accept_read_late_does_not_add_another_second() {
        // O app já tinha terminado quando o `aceito` foi lido: o 1 s é um só.
        let app = App::before_accept(awake());
        let board = Arc::clone(&app.board);
        let began = Instant::now();
        app.send(Event::AppEnded).unwrap();
        let feeder = thread::spawn(move || {
            thread::sleep(Duration::from_millis(700));
            app.send(line("aceito")).unwrap();
            thread::sleep(Duration::from_millis(1500));
        });
        assert!(wait_for_accept(&board, Duration::from_secs(5)));
        let acted = Cell::new(Duration::ZERO);
        let act = || acted.set(began.elapsed());
        follow_app(&board, &*awake(), &act, &mut |_| {});
        feeder.join().unwrap();
        assert!(acted.get() > Duration::from_millis(700), "{acted:?}");
        assert!(acted.get() < Duration::from_millis(1300), "{acted:?}");
    }

    #[test]
    fn flood_before_accept_does_not_extend_the_wait() {
        let app = App::before_accept(awake());
        let board = Arc::clone(&app.board);
        let began = Instant::now();
        // Sem pausa, para que o canal nunca esvazie.
        thread::spawn(move || flood(&app, Duration::from_secs(3)));
        assert!(!wait_for_accept(&board, Duration::from_millis(500)));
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
        let log = follow(1.0, vec![Event::AppEnded], |app| {
            thread::sleep(Duration::from_millis(300));
            app.send(closing(0.5)).unwrap();
            app.send(Event::EndOfChannel).unwrap();
        });
        assert_eq!(log.last().unwrap(), "fim normal", "{log:?}");

        // Um canal que não acaba não prende o Guardian.
        let began = Instant::now();
        let log = follow(1.0, vec![Event::AppEnded], |app| {
            thread::sleep(Duration::from_millis(1500));
            drop(app);
        });
        assert_eq!(log.last().unwrap(), "saída sem aviso", "{log:?}");
        assert!(began.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn cut_message_does_not_count() {
        let queued = vec![Event::Cut, Event::EndOfChannel, Event::AppEnded];
        let log = follow(1.0, queued, |_| {});
        assert_eq!(log.last().unwrap(), "saída sem aviso", "{log:?}");
        assert_eq!(totals(&log), ["mensagem cortada no fim do canal, total=1"]);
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
        assert_eq!(count(&log, "travado"), 1, "{log:?}");
        assert_eq!(
            totals(&log),
            [
                "linha desconhecida, total=1",
                "linha que não é texto, total=1",
                "sinal de vida com instante ilegível, total=2",
                "sinal de vida com instante no futuro, total=1",
            ]
        );
    }

    #[test]
    fn hung_after_closing_has_its_own_line() {
        let log = follow(16.0, vec![closing(1.0), closing(6.0)], end_after(800));
        assert_eq!(count(&log, "travado ao fechar"), 1, "{log:?}");
        assert_eq!(totals(&log), ["encerrando repetido, total=1"]);
        assert_eq!(log.last().unwrap(), "fim normal", "{log:?}");
    }

    #[test]
    fn panic_in_the_feeding_thread_still_ends_the_app() {
        // Sem o fim do app, o laço esperaria para sempre, e o teste que falhou
        // nunca apareceria. O quadro é conferido antes para não ficar preso aqui.
        let clock: Clock = Arc::new(|| s(1.0));
        let app = App::accepted(Arc::clone(&clock));
        let board = Arc::clone(&app.board);
        let feeder = thread::spawn(move || {
            app.send(alive(0.5)).unwrap();
            panic!("pânico simulado");
        });
        assert!(feeder.join().is_err());
        assert_eq!(board.look().app_ended_at, Some(s(1.0)));
        let log = follow_at(&board, &clock);
        assert_eq!(log.last().unwrap(), "saída sem aviso", "{log:?}");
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
