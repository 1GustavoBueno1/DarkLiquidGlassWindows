//! Parte 1 da 2.2 com processos de verdade.
//!
//! Só rodam executáveis descartáveis: cópias do `app-falso` e do
//! `guardian-teste`, cada teste em uma pasta nova. O `guardian.exe` real é
//! apenas lido. Nenhum teste grava na pasta real do usuário: ela é comparada
//! antes e depois de cada um.

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use guardian::lock;
use guardian::platform::Process;
use guardian::watch::exit;

const APP: &str = "liquid-glass-windows.exe";
const GUARDIAN: &str = "guardian.exe";
const MARKER: &str = "pasta-descartavel.teste";
const NO_MARKER: i32 = 90;
/// Com este arquivo entre os extras, a cena nasce sem Guardian.
const NO_GUARDIAN: &str = "sem-guardian";

/// Pastas que o app recebe no lugar das reais e que têm de continuar vazias.
const CONTROLS: [&str; 5] = ["TMP", "TEMP", "USERPROFILE", "APPDATA", "atual"];

fn secs(seconds: f64) -> Duration {
    Duration::from_secs_f64(seconds)
}

// ---------------------------------------------------------------- conferência

/// Caminho relativo e conteúdo; `None` é uma pasta.
type Snapshot = BTreeMap<PathBuf, Option<Vec<u8>>>;

/// Locais que não podem mudar durante um teste.
struct Watched {
    places: Vec<Place>,
}

struct Place {
    path: PathBuf,
    is_scene: bool,
    before: Snapshot,
}

impl Watched {
    /// Nada é ignorado nestes locais. É a regra da pasta real.
    fn new(places: Vec<PathBuf>) -> Self {
        let mut watched = Self { places: Vec::new() };
        for path in places {
            watched.add(path, false);
        }
        watched
    }

    /// Acrescenta uma cena. Só nela a pasta `dados` pode mudar.
    fn with_scene(mut self, scene: &Path) -> Self {
        self.add(scene.to_owned(), true);
        self
    }

    fn add(&mut self, path: PathBuf, is_scene: bool) {
        let before = snapshot(&path, is_scene);
        self.places.push(Place {
            path,
            is_scene,
            before,
        });
    }

    fn changes(&self) -> Vec<String> {
        let mut changes = Vec::new();
        for Place {
            path: place,
            is_scene,
            before,
        } in &self.places
        {
            let after = snapshot(place, *is_scene);
            let paths = before.keys().chain(after.keys());
            for path in paths.collect::<std::collections::BTreeSet<_>>() {
                let what = match (before.get(path), after.get(path)) {
                    (Some(_), None) => "sumiu",
                    (None, Some(_)) => "apareceu",
                    (old, new) if old != new => "mudou",
                    _ => continue,
                };
                changes.push(format!("{what}: {}", place.join(path).display()));
            }
        }
        changes
    }
}

/// Tudo o que há em `place`. Em uma cena, menos a pasta `dados` e o conteúdo
/// dela: a única ignorada, e só com esse nome exato (E03). Um arquivo `dados`
/// não é ignorado.
fn snapshot(place: &Path, is_scene: bool) -> Snapshot {
    let mut found = Snapshot::new();
    let mut waiting = vec![PathBuf::new()];
    while let Some(path) = waiting.pop() {
        let full = place.join(&path);
        let Ok(kind) = fs::symlink_metadata(&full) else {
            continue;
        };
        if kind.is_dir() {
            for entry in fs::read_dir(&full).unwrap() {
                let child = path.join(entry.unwrap().file_name());
                // Segue atalhos de pasta, como a vigilância. Sem resposta, não
                // dá para saber o que é: entra na comparação.
                let ignored = is_scene
                    && child == Path::new("dados")
                    && fs::metadata(place.join(&child)).is_ok_and(|kind| kind.is_dir());
                if !ignored {
                    waiting.push(child);
                }
            }
            found.insert(path, None);
        } else {
            found.insert(path, Some(fs::read(&full).unwrap()));
        }
    }
    found
}

/// A pasta de dados do produto, achada pelo ambiente normal do teste, sem usar
/// o código que está sendo testado.
fn real_folder() -> PathBuf {
    PathBuf::from(std::env::var_os("USERPROFILE").unwrap())
        .join(r"AppData\Local\com.darkliquidglass.windows\guardian-lab")
}

/// E02: com o app aberto, a comparação não vale. Só lê; não cria nem tranca.
fn refuse_if_in_use(real: &Path, when: &str) -> Result<(), String> {
    const LOCK_VIOLATION: i32 = 33;
    for name in ["instance.lock", "guardian.lock"] {
        let read = fs::read(real.join(name));
        if read.is_err_and(|error| error.raw_os_error() == Some(LOCK_VIOLATION)) {
            return Err(format!(
                "Feche o Dark Liquid Glass e rode de novo. A pasta real {when}: {name}."
            ));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------- cenas

fn unique(name: &str) -> String {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("{name}-{}-{next}", std::process::id())
}

/// Pasta de trabalho dentro de `target/tmp`.
fn workspace(kind: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(kind);
    fs::create_dir_all(&folder).unwrap();
    folder
}

/// Um teste: a pasta descartável, os executáveis e a conferência do fim.
struct Scene {
    root: PathBuf,
    real: PathBuf,
    watched: Watched,
    finished: bool,
}

impl Scene {
    fn new(name: &str, script: &str) -> Self {
        Self::with(name, |folder| {
            fs::write(folder.join(MARKER), script).unwrap();
        })
    }

    /// `extras` prepara o que o teste declara antes de começar.
    fn with(name: &str, extras: impl FnOnce(&Path)) -> Self {
        Self::try_with(name, real_folder(), extras).unwrap_or_else(|error| panic!("{error}"))
    }

    fn try_with(name: &str, real: PathBuf, extras: impl FnOnce(&Path)) -> Result<Self, String> {
        refuse_if_in_use(&real, "está em uso")?;
        // Monta fora da pasta vigiada e só então muda de lugar: assim a
        // vigilância vê a cena aparecer pronta, e qualquer outra mudança nela
        // já é uma violação.
        let id = unique(name);
        let draft = workspace("preparo").join(&id);
        for control in CONTROLS {
            fs::create_dir_all(draft.join("controle").join(control)).unwrap();
        }
        fs::copy(env!("CARGO_BIN_EXE_app-falso"), draft.join(APP)).unwrap();
        extras(&draft);
        if !draft.join(NO_GUARDIAN).exists() {
            fs::copy(env!("CARGO_BIN_EXE_guardian-teste"), draft.join(GUARDIAN)).unwrap();
        }
        let root = workspace("cenas").join(&id);
        // O antivírus pode segurar um executável recém-copiado por um instante.
        eventually("mover a cena", secs(10.0), || {
            fs::rename(&draft, &root).is_ok()
        });
        let watched = Watched::new(vec![real.clone()]).with_scene(&root);
        Ok(Self {
            root,
            real,
            watched,
            finished: false,
        })
    }

    fn data(&self) -> PathBuf {
        self.root.join("dados")
    }

    fn create_data(&self) {
        fs::create_dir(self.data()).unwrap();
    }

    /// Um executável da cena, com as pastas de controle no lugar das reais e
    /// sem capturar a saída (E05).
    fn command(&self, exe: &Path) -> Command {
        let controls = self.root.join("controle");
        let mut command = Command::new(exe);
        command
            .current_dir(controls.join("atual"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        for name in &CONTROLS[..4] {
            command.env(name, controls.join(name));
        }
        command
    }

    /// Um app que só existe: não abre a `Session` nem toca em `dados`.
    fn idle_app(&self) -> Owned {
        Owned::spawn(self.command(&self.root.join(APP)).arg("parado"))
    }

    fn guardian(&self, args: &[String]) -> Direct {
        Direct::spawn(self.command(&self.root.join(GUARDIAN)).args(args))
    }

    fn guardian_for(&self, app: &Owned) -> Direct {
        self.guardian(&args_for(app))
    }

    fn guardian_log(&self) -> Vec<LogLine> {
        read_log(&self.data().join("guardian.log"))
    }

    fn log_has(&self, start: &str) -> bool {
        self.guardian_log()
            .iter()
            .any(|line| line.text.starts_with(start))
    }

    /// Espera uma linha aparecer no log do Guardian.
    fn wait_log(&self, start: &str, within: Duration) -> LogLine {
        eventually(&format!("log com {start:?}"), within, || {
            self.log_has(start)
        });
        let mut lines = self.guardian_log().into_iter();
        lines.find(|line| line.text.starts_with(start)).unwrap()
    }

    fn guardian_lock_is_free(&self) -> bool {
        lock::acquire(&self.data().join("guardian.lock"), Duration::ZERO)
            .unwrap()
            .is_some()
    }

    /// O `app-falso` com a `Session` real. Cada passo é um argumento.
    fn app(&self, steps: &[&str]) -> Owned {
        Owned::spawn(self.command(&self.root.join(APP)).args(steps))
    }

    /// Roda o app até o fim e exige que ele termine em `within`.
    fn run_app(&self, steps: &[&str], within: Duration) {
        assert_eq!(self.app(steps).wait(within).0, 0, "{:?}", self.app_log());
    }

    fn app_log(&self) -> Vec<LogLine> {
        read_log(&self.data().join("app-falso.log"))
    }

    fn app_said(&self, start: &str) -> Vec<LogLine> {
        let mut lines = self.app_log();
        lines.retain(|line| line.text.starts_with(start));
        lines
    }

    fn wait_app(&self, start: &str, within: Duration) -> LogLine {
        eventually(&format!("app-falso.log com {start:?}"), within, || {
            !self.app_said(start).is_empty()
        });
        self.app_said(start).remove(0)
    }

    fn phases(&self) -> Vec<String> {
        let lines = self.app_said("fase=");
        lines.iter().map(|line| line.text[5..].to_owned()).collect()
    }

    /// PIDs dos Guardians criados pelo app, em ordem.
    fn created(&self) -> Vec<u32> {
        let lines = self.app_said("criado pid=");
        lines
            .iter()
            .map(|l| l.text[11..].parse().unwrap())
            .collect()
    }

    /// Um Guardian desta cena que ainda não terminou.
    fn living(&self, pid: u32) -> Option<Process> {
        let process = Process::open(pid).ok()?;
        // O PID pode já ser de outro programa.
        let exe = process.exe().ok()?.canonicalize().ok()?;
        let ours = exe == self.root.join(GUARDIAN).canonicalize().ok()?;
        (ours && !process.wait(Some(Duration::ZERO)).unwrap()).then_some(process)
    }

    fn living_guardians(&self) -> usize {
        let created = self.created();
        created
            .iter()
            .filter(|&&pid| self.living(pid).is_some())
            .count()
    }

    /// Um Guardian por vez: antes de cada nova chamada de criação, o término do
    /// anterior já tem de estar confirmado.
    fn assert_one_at_a_time(&self) {
        let mut open: BTreeMap<u32, u32> = BTreeMap::new();
        for line in self.app_log() {
            let app = line.pid;
            if line.text == "fase=Opening" {
                // Outro app: o Windows reutiliza PIDs, e os 100 fechamentos
                // seguidos chegam a repetir algum.
                open.remove(&app);
            } else if let Some(living) = line.text.strip_prefix("chamada vivos=") {
                assert_eq!(living, "0", "o Windows ainda mostra outro vivo");
                assert_eq!(open.get(&app), None, "dois ao mesmo tempo");
            } else if let Some(pid) = line.text.strip_prefix("criado pid=") {
                open.insert(app, pid.parse().unwrap());
            } else if let Some(pid) = line.text.strip_prefix("terminou pid=") {
                assert_eq!(open.remove(&app), Some(pid.parse().unwrap()));
            }
        }
    }

    /// A conferência obrigatória do fim de cada teste.
    fn finish(mut self) {
        self.finished = true;
        for pid in self.created() {
            if let Some(guardian) = self.living(pid) {
                assert!(guardian.wait(Some(secs(20.0))).unwrap(), "Guardian solto");
            }
        }
        self.assert_one_at_a_time();
        refuse_if_in_use(&self.real, "foi aberta durante os testes")
            .unwrap_or_else(|error| panic!("{error}"));
        let changes = self.watched.changes();
        assert!(changes.is_empty(), "mudou fora de dados: {changes:#?}");
    }
}

impl Drop for Scene {
    fn drop(&mut self) {
        if !self.finished && !thread::panicking() {
            panic!("o teste acabou sem chamar finish()");
        }
    }
}

/// Linhas completas do log; vazio se ele não existir.
fn read_log(path: &Path) -> Vec<LogLine> {
    let text = fs::read_to_string(path).unwrap_or_default();
    let complete = text.rfind('\n').map_or("", |end| &text[..end]);
    complete.lines().map(LogLine::parse).collect()
}

/// `unix_ms=… acordado_ms=… pid=… <texto>`
#[derive(Debug, Clone)]
struct LogLine {
    awake: Duration,
    pid: u32,
    text: String,
}

impl LogLine {
    fn parse(line: &str) -> Self {
        let mut parts = line.splitn(4, ' ');
        let mut value = |name: &str| {
            let part = parts.next().unwrap();
            let value = part.strip_prefix(name).unwrap_or_else(|| panic!("{line}"));
            value.parse::<u64>().unwrap()
        };
        value("unix_ms=");
        let awake = Duration::from_millis(value("acordado_ms="));
        let pid = value("pid=") as u32;
        let text = parts.next().unwrap().to_owned();
        Self { awake, pid, text }
    }
}

// ------------------------------------------------------------------ processos

/// Um processo criado pelo teste, encerrado junto com ele.
struct Owned(Child);

impl Owned {
    fn spawn(command: &mut Command) -> Self {
        Self(command.spawn().unwrap())
    }

    fn pid(&self) -> u32 {
        self.0.id()
    }

    fn started(&self) -> u64 {
        Process::of_child(&self.0).unwrap().started().unwrap()
    }

    fn is_alive(&self) -> bool {
        !Process::of_child(&self.0)
            .unwrap()
            .wait(Some(Duration::ZERO))
            .unwrap()
    }

    /// Código de saída e quanto o processo ainda levou para terminar.
    fn wait(&mut self, within: Duration) -> (i32, Duration) {
        let began = Instant::now();
        let ended = Process::of_child(&self.0)
            .unwrap()
            .wait(Some(within))
            .unwrap();
        assert!(ended, "não terminou em {within:?}");
        (self.0.wait().unwrap().code().unwrap(), began.elapsed())
    }

    fn kill(&mut self) {
        self.0.kill().unwrap();
        self.0.wait().unwrap();
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // Pode já ter terminado.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Um Guardian criado pelo próprio teste, que fala direto pelo canal.
struct Direct {
    process: Owned,
    input: Option<ChildStdin>,
    lines: Receiver<String>,
}

impl Direct {
    fn spawn(command: &mut Command) -> Self {
        let mut process = Owned::spawn(command.stdin(Stdio::piped()).stdout(Stdio::piped()));
        let output = process.0.stdout.take().unwrap();
        let (sender, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                let _ = sender.send(line);
            }
        });
        Self {
            input: process.0.stdin.take(),
            process,
            lines,
        }
    }

    fn expect(&self, line: &str, within: Duration) {
        let got = self.lines.recv_timeout(within);
        assert_eq!(got.as_deref(), Ok(line));
    }

    fn expect_silence(&self, during: Duration) {
        assert!(self.lines.recv_timeout(during).is_err());
    }

    fn send(&mut self, text: &str) {
        let input = self.input.as_mut().unwrap();
        input.write_all(text.as_bytes()).unwrap();
        input.flush().unwrap();
    }

    fn close_channel(&mut self) {
        self.input = None;
    }

    /// Chega até `ativo`.
    fn activate(&mut self) {
        self.expect("pronto", secs(3.0));
        self.send("aceito\n");
        self.expect("ativo", secs(3.0));
    }

    fn assert_refused(mut self, scene: &Scene, code: u8) {
        assert_eq!(self.process.wait(secs(5.0)).0, i32::from(code));
        assert!(self.lines.recv().is_err(), "respondeu antes de recusar");
        assert!(!scene.data().exists(), "a recusa deixou rastro");
    }
}

fn args_for(app: &Owned) -> Vec<String> {
    args(app.pid(), app.started())
}

fn args(pid: u32, started: u64) -> Vec<String> {
    let (pid, started) = (pid.to_string(), started.to_string());
    ["--app-pid", &pid, "--app-started", &started]
        .map(str::to_owned)
        .to_vec()
}

fn eventually(what: &str, within: Duration, mut done: impl FnMut() -> bool) {
    let began = Instant::now();
    while !done() {
        assert!(
            began.elapsed() < within,
            "não aconteceu em {within:?}: {what}"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

fn now_line(word: &str) -> String {
    let now = guardian::platform::awake_time().unwrap();
    format!("{word} {}\n", now.as_nanos() / 100)
}

// ----------------------------------------------------- a própria conferência

#[test]
fn outside_write_is_detected() {
    let folder = workspace("negativos").join(unique("fora"));
    let real = folder.join("papel-da-real");
    let scene = folder.join("papel-da-cena");
    fs::create_dir_all(&real).unwrap();
    for control in CONTROLS {
        fs::create_dir_all(scene.join("controle").join(control)).unwrap();
    }
    let mut targets = vec![real.clone(), scene.clone()];
    targets.extend(CONTROLS.map(|name| scene.join("controle").join(name)));
    for target in targets {
        let watched = Watched::new(vec![real.clone()]).with_scene(&scene);
        assert_eq!(watched.changes(), Vec::<String>::new());
        fs::write(target.join("proposital.txt"), "x").unwrap();
        assert_eq!(watched.changes().len(), 1, "{}", target.display());
    }

    // A pasta real que não existia não pode aparecer, nem vazia.
    let absent = folder.join("ausente");
    let watched = Watched::new(vec![absent.clone()]);
    fs::create_dir(&absent).unwrap();
    assert_eq!(watched.changes().len(), 1);
}

#[test]
fn undeclared_file_is_detected() {
    let scene = workspace("negativos").join(unique("declarado"));
    fs::create_dir(&scene).unwrap();
    fs::write(scene.join(APP), "app").unwrap();
    let watched = Watched::new(vec![]).with_scene(&scene);

    fs::create_dir(scene.join("dados")).unwrap();
    fs::write(scene.join("dados").join("log.txt"), "a").unwrap();
    fs::write(scene.join("dados").join("log.txt"), "b").unwrap();
    assert_eq!(watched.changes(), Vec::<String>::new());

    fs::create_dir(scene.join("dados-2")).unwrap();
    assert_eq!(watched.changes().len(), 1);
    fs::write(scene.join("extra.txt"), "x").unwrap();
    assert_eq!(watched.changes().len(), 2);
    fs::write(scene.join(APP), "ppa").unwrap();
    assert_eq!(watched.changes().len(), 3);
}

#[test]
fn file_named_dados_is_detected() {
    let scene = workspace("negativos").join(unique("dados-arquivo"));
    let data = scene.join("dados");
    fs::create_dir(&scene).unwrap();
    let watched = Watched::new(vec![]).with_scene(&scene);
    fs::write(&data, "x").unwrap();
    let appeared = [format!("apareceu: {}", data.display())];
    assert_eq!(watched.changes(), appeared);

    // Era pasta, com conteúdo, e virou arquivo.
    let scene = workspace("negativos").join(unique("dados-virou-arquivo"));
    let data = scene.join("dados");
    fs::create_dir_all(&data).unwrap();
    fs::write(data.join("log.txt"), "a").unwrap();
    let watched = Watched::new(vec![]).with_scene(&scene);
    assert_eq!(watched.changes(), Vec::<String>::new());
    fs::rename(&data, scene.with_file_name(unique("dados-antiga"))).unwrap();
    fs::write(&data, "x").unwrap();
    let appeared = [format!("apareceu: {}", data.display())];
    assert_eq!(watched.changes(), appeared);
}

#[test]
fn nothing_is_ignored_in_the_real_folder() {
    // O mesmo caminho de qualquer cena, com uma pasta descartável no papel da
    // real. `dados` é livre na cena, e só nela.
    let folder = workspace("negativos").join(unique("real-com-dados"));
    let real = folder.join("papel-da-real");
    fs::create_dir_all(&real).unwrap();
    let scene = Scene::try_with("real-com-dados", real.clone(), |_| {}).unwrap();
    scene.create_data();
    fs::write(scene.data().join("log.txt"), "a").unwrap();
    assert_eq!(scene.watched.changes(), Vec::<String>::new());

    let data = real.join("dados");
    fs::create_dir(&data).unwrap();
    fs::write(data.join("log.txt"), "a").unwrap();
    let appeared =
        [data.clone(), data.join("log.txt")].map(|path| format!("apareceu: {}", path.display()));
    assert_eq!(scene.watched.changes(), appeared);

    // Tira a prova de lá, para a conferência do fim valer para o resto.
    fs::rename(&data, folder.join("retirada")).unwrap();
    scene.finish();
}

#[test]
fn open_app_fails_with_clear_message() {
    for name in ["instance.lock", "guardian.lock"] {
        let real = workspace("negativos").join(unique("aberto"));
        fs::create_dir(&real).unwrap();
        let held = lock::acquire(&real.join(name), Duration::ZERO).unwrap();
        assert!(held.is_some());
        let mut prepared = false;
        let scene = Scene::try_with("nunca", real.clone(), |_| prepared = true);
        assert_eq!(
            scene.err().unwrap(),
            format!("Feche o Dark Liquid Glass e rode de novo. A pasta real está em uso: {name}.")
        );
        assert!(!prepared, "a conferência tem de vir antes de tudo");
        drop(held);
        refuse_if_in_use(&real, "está em uso").unwrap();
    }
}

// ------------------------------------------------------- executáveis e código

#[test]
fn test_binaries_need_marker() {
    let scene = Scene::with("sem-marca", |_| {});
    for (exe, args) in [(APP, vec!["parado".to_owned()]), (GUARDIAN, args(4, 1))] {
        let mut process = Owned::spawn(scene.command(&scene.root.join(exe)).args(args));
        assert_eq!(process.wait(secs(5.0)).0, NO_MARKER, "{exe}");
    }
    assert!(!scene.data().exists());
    scene.finish();
}

#[test]
fn product_has_no_test_script() {
    let has_marker = |exe: &str| {
        let bytes = fs::read(exe).unwrap();
        bytes
            .windows(MARKER.len())
            .any(|window| window == MARKER.as_bytes())
    };
    assert!(!has_marker(env!("CARGO_BIN_EXE_guardian")));
    // Controle: a busca encontra o nome onde ele existe.
    assert!(has_marker(env!("CARGO_BIN_EXE_guardian-teste")));
}

#[test]
fn product_never_uses_from_root() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = |path: &str| {
        let text = fs::read_to_string(repo.join(path)).unwrap();
        // Só o código do produto: os testes de cada módulo ficam no fim.
        text.split("#[cfg(test)]").next().unwrap().to_owned()
    };
    let library = fs::read_dir(repo.join("crates/guardian/src")).unwrap();
    for entry in library {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|extension| extension != "rs") {
            continue;
        }
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        let text = source(&format!("crates/guardian/src/{name}"));
        let uses = text.matches("from_root").count();
        let definitions = text.matches("pub fn from_root(").count();
        assert_eq!(uses, definitions, "{name}");
        assert_eq!(definitions, usize::from(name == "lib.rs"), "{name}");
    }
    for name in ["app-falso", "guardian-teste"] {
        let text = source(&format!("crates/guardian/src/bin/{name}.rs"));
        assert!(text.contains("Dirs::from_root("), "{name}");
    }
    for path in ["crates/guardian/src/main.rs", "src-tauri/src/lib.rs"] {
        let text = source(path);
        assert!(text.contains("Dirs::for_user()"), "{path}");
        assert!(!text.contains("from_root"), "{path}");
    }
}

// ------------------------------------------------------------ quem é o app

#[test]
fn wrong_start_time_is_rejected() {
    let scene = Scene::new("horario", "");
    let app = scene.idle_app();
    let wrong = args(app.pid(), app.started() + 1);
    scene
        .guardian(&wrong)
        .assert_refused(&scene, exit::WRONG_APP);
    assert!(app.is_alive());
    drop(app);
    scene.finish();
}

#[test]
fn other_program_is_rejected() {
    let scene = Scene::with("outro-programa", |folder| {
        let app = env!("CARGO_BIN_EXE_app-falso");
        fs::write(folder.join(MARKER), "").unwrap();
        fs::copy(app, folder.join("outro.exe")).unwrap();
        let other = folder.join("outra-pasta");
        fs::create_dir(&other).unwrap();
        fs::write(other.join(MARKER), "").unwrap();
        fs::copy(app, other.join(APP)).unwrap();
    });
    for exe in [
        scene.root.join("outro.exe"),
        scene.root.join("outra-pasta").join(APP),
    ] {
        let other = Owned::spawn(scene.command(&exe).arg("parado"));
        scene
            .guardian(&args_for(&other))
            .assert_refused(&scene, exit::WRONG_APP);
        assert!(other.is_alive(), "{}", exe.display());
    }
    scene.finish();
}

#[test]
fn expected_exe_cannot_be_passed() {
    let scene = Scene::new("argumento", "");
    let app = scene.idle_app();
    let good = args_for(&app);
    for extra in [
        "liquid-glass-windows.exe",
        "--app-exe=outro.exe",
        r"C:\outro.exe",
    ] {
        let mut args = good.clone();
        args.push(extra.to_owned());
        scene
            .guardian(&args)
            .assert_refused(&scene, exit::BAD_ARGUMENTS);
    }
    drop(app);
    scene.finish();
}

#[test]
fn refusals_leave_no_trace() {
    let scene = Scene::new("recusas", "");
    let app = scene.idle_app();
    let good = args_for(&app);
    let swapped = vec![
        good[2].clone(),
        good[3].clone(),
        good[0].clone(),
        good[1].clone(),
    ];
    let mut negative = good.clone();
    negative[1] = "-1".to_owned();
    for bad in [vec![], good[..2].to_vec(), swapped, negative] {
        scene
            .guardian(&bad)
            .assert_refused(&scene, exit::BAD_ARGUMENTS);
    }
    scene
        .guardian(&args(0, 1))
        .assert_refused(&scene, exit::WRONG_APP);
    // Tudo certo, mas o app não preparou a pasta: o Guardian não a cria.
    scene
        .guardian(&good)
        .assert_refused(&scene, exit::UNUSABLE_FOLDER);
    drop(app);
    scene.finish();
}

// ------------------------------------------------------------------- aceite

#[test]
fn unaccepted_guardian_never_acts() {
    let scene = Scene::new("sem-aceite", "");
    scene.create_data();
    let app = scene.idle_app();
    let mut guardian = scene.guardian_for(&app);
    guardian.expect("pronto", secs(3.0));
    let ready = Instant::now();
    // Uma mensagem fora de hora não vale como aceite.
    guardian.send(&now_line("vivo"));
    let (code, _) = guardian.process.wait(secs(8.0));
    let waited = ready.elapsed();
    assert_eq!(code, i32::from(exit::NOT_ACCEPTED));
    assert!(waited > secs(4.5) && waited < secs(6.0), "{waited:?}");
    assert!(app.is_alive());
    let left: Vec<_> = fs::read_dir(scene.data())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(left, ["guardian.lock"]);

    // A mesma espera, com `aceito` aos 3 s.
    let mut guardian = scene.guardian_for(&app);
    guardian.expect("pronto", secs(3.0));
    guardian.expect_silence(secs(3.0));
    guardian.send("aceito\n");
    // 3 s, como em `activate`: criar o log pode demorar mais de 1 s quando o
    // Windows segura a criação de arquivos (medido: até 1,6 s).
    guardian.expect("ativo", secs(3.0));
    drop((guardian, app));
    scene.finish();
}

#[test]
fn app_dies_before_accept() {
    let scene = Scene::new("morre-antes", "");
    scene.create_data();
    let mut app = scene.idle_app();
    let mut guardian = scene.guardian_for(&app);
    guardian.expect("pronto", secs(3.0));
    app.kill();
    // O canal fica aberto: quem decide é o fim do processo.
    let (code, waited) = guardian.process.wait(secs(3.0));
    assert_eq!(code, i32::from(exit::NOT_ACCEPTED));
    assert!(waited < secs(2.0), "{waited:?}");
    assert!(scene.guardian_lock_is_free());
    assert!(!scene.data().join("guardian.log").exists());
    scene.finish();
}

#[test]
fn second_guardian_is_refused_by_the_lock() {
    let scene = Scene::new("dois-guardians", "");
    scene.create_data();
    let app = scene.idle_app();
    let mut first = scene.guardian_for(&app);
    first.activate();
    let mut second = scene.guardian_for(&app);
    assert_eq!(second.process.wait(secs(5.0)).0, i32::from(exit::LOCK_BUSY));
    assert!(second.lines.recv().is_err());
    drop((first, app));
    scene.finish();
}

// --------------------------------------------------------------- vigilância

#[test]
fn cut_message_is_ignored() {
    let scene = Scene::new("cortada", "");
    scene.create_data();
    let mut app = scene.idle_app();
    let mut guardian = scene.guardian_for(&app);
    guardian.activate();
    guardian.send(now_line("encerrando").trim_end());
    guardian.close_channel();
    app.kill();
    assert_eq!(guardian.process.wait(secs(3.0)).0, 0);
    assert!(scene.log_has("saída sem aviso"));
    assert!(!scene.log_has("fim normal"));
    scene.finish();
}

#[test]
fn channel_is_read_before_classifying() {
    // O Guardian só volta a ler 600 ms depois de `aceito`; até lá, o app já
    // avisou e saiu.
    let scene = Scene::new("le-antes", "1 ler#2 atrasar 600");
    scene.create_data();
    let mut app = scene.idle_app();
    let mut guardian = scene.guardian_for(&app);
    guardian.activate();
    guardian.send(&now_line("encerrando"));
    guardian.close_channel();
    app.kill();
    let (code, waited) = guardian.process.wait(secs(3.0));
    assert_eq!(code, 0);
    assert!(waited > secs(0.3), "não esperou o canal: {waited:?}");
    assert!(scene.log_has("fim normal"));
    assert!(!scene.log_has("saída sem aviso"));
    scene.finish();
}

#[test]
fn future_or_unreadable_alive_is_ignored() {
    let scene = Scene::new("instante-ruim", "");
    scene.create_data();
    let app = scene.idle_app();
    let mut guardian = scene.guardian_for(&app);
    guardian.activate();
    let active = Instant::now();
    let future = guardian::platform::awake_time().unwrap() + secs(3600.0);
    thread::sleep(secs(5.0));
    guardian.send(&format!("vivo {}\n", future.as_nanos() / 100));
    guardian.send("vivo \nvivo -5\nvivo 12a\n");
    scene.wait_log("travado", secs(12.0));
    let waited = active.elapsed();
    assert!(waited > secs(14.9) && waited < secs(17.0), "{waited:?}");
    // Os totais são gravados antes do `travado`.
    let ignored: Vec<_> = scene
        .guardian_log()
        .into_iter()
        .filter_map(|line| line.text.strip_prefix("ignorado: ").map(str::to_owned))
        .collect();
    assert_eq!(
        ignored,
        [
            "sinal de vida com instante ilegível, total=3",
            "sinal de vida com instante no futuro, total=1"
        ]
    );
    drop((guardian, app));
    scene.finish();
}

#[test]
fn noise_does_not_extend_limit() {
    // Dois casos ao mesmo tempo, cada um na sua cena.
    let unknown = thread::spawn(|| {
        let scene = Scene::new("ruido", "");
        scene.create_data();
        let app = scene.idle_app();
        let mut guardian = scene.guardian_for(&app);
        guardian.activate();
        let accepted = scene.wait_log("vigiando", secs(1.0)).awake;
        for _ in 0..14 {
            guardian.send("bom dia\n");
            thread::sleep(secs(1.0));
        }
        let hung = scene.wait_log("travado sem_sinal", secs(4.0)).awake;
        let waited = hung - accepted;
        assert!(waited > secs(14.9) && waited < secs(17.0), "{waited:?}");
        drop((guardian, app));
        scene.finish();
    });
    let repeated = thread::spawn(|| {
        let scene = Scene::new("repetido", "");
        scene.create_data();
        let app = scene.idle_app();
        let mut guardian = scene.guardian_for(&app);
        guardian.activate();
        guardian.send(&now_line("encerrando"));
        let first = scene.wait_log("encerrando", secs(1.0)).awake;
        for _ in 0..2 {
            thread::sleep(secs(5.0));
            guardian.send(&now_line("encerrando"));
        }
        let hung = scene.wait_log("travado ao fechar", secs(7.0)).awake;
        let waited = hung - first;
        assert!(waited > secs(14.9) && waited < secs(17.0), "{waited:?}");
        drop((guardian, app));
        scene.finish();
    });
    unknown.join().unwrap();
    repeated.join().unwrap();
}

// ------------------------------------------------------- app com a `Session`

/// Milissegundos de um campo `nome=valor` da linha.
fn field(line: &LogLine, name: &str) -> u64 {
    let mut words = line.text.split(' ');
    let value = words.find_map(|word| word.strip_prefix(name)?.strip_prefix('='));
    value.unwrap_or_else(|| panic!("{line:?}")).parse().unwrap()
}

#[test]
fn clean_close_is_not_failure() {
    let scene = Scene::new("fim-normal", "");
    scene.run_app(&["ativo", "vivos 3", "fechar"], secs(10.0));
    scene.wait_log("fim normal", secs(3.0));
    assert!(!scene.log_has("saída sem aviso") && !scene.log_has("travado"));
    assert_eq!(scene.phases(), ["Opening", "Active", "Closed"]);
    let closed = &scene.app_said("fechou")[0];
    assert!(closed.text.contains("restored=true announced=true"));
    assert!(scene.log_has("primeiro sinal de vida"));
    scene.finish();
}

#[test]
fn kill_is_detected() {
    let scene = Scene::new("morte", "");
    let mut app = scene.app(&["ativo", "vivos 60"]);
    scene.wait_app("fase=Active", secs(5.0));
    let killed = Instant::now();
    app.kill();
    scene.wait_log("saída sem aviso", secs(2.0));
    assert!(killed.elapsed() < secs(2.0));
    assert!(!scene.log_has("fim normal"));

    // Sair sem fechar a `Session` também não é fechamento normal.
    scene.run_app(&["ativo"], secs(5.0));
    eventually("segunda saída", secs(2.0), || {
        let log = scene.guardian_log();
        log.iter().filter(|l| l.text == "saída sem aviso").count() == 2
    });
    scene.finish();
}

#[test]
fn crash_is_detected() {
    // Uma queda de verdade passa pelo relatório de erros do Windows, que pode
    // segurar o processo por um tempo (E14): aqui só o resultado importa.
    let scene = Scene::new("queda", "");
    let mut app = scene.app(&["ativo", "vivos 1", "cair"]);
    assert_ne!(app.wait(secs(30.0)).0, 0);
    scene.wait_log("saída sem aviso", secs(2.0));
    assert!(!scene.log_has("fim normal"));
    scene.finish();
}

#[test]
fn late_ready_loses_authority() {
    let scene = Scene::new("pronto-tarde", "1 pronto atrasar 3000");
    scene.run_app(&["ativo", "vivos 20", "fechar"], secs(35.0));
    let created = scene.created();
    assert_eq!(created.len(), 2);
    let log = scene.guardian_log();
    assert!(log.iter().all(|line| line.pid == created[1]), "{log:?}");
    assert_eq!(scene.app_said("escreveu aceito").len(), 1);
    assert_eq!(scene.phases(), ["Opening", "Active", "Closed"]);
    assert!(!scene.log_has("travado"));
    scene.wait_log("fim normal", secs(3.0));
    scene.finish();
}

#[test]
fn late_active_loses_authority() {
    let scene = Scene::new("ativo-tarde", "1 ativo atrasar 3000");
    scene.run_app(&["ativo", "vivos 4", "fechar"], secs(20.0));
    let created = scene.created();
    assert_eq!(created.len(), 2);
    let ended = scene.app_said("terminou pid=").remove(0);
    assert_eq!(ended.text, format!("terminou pid={}", created[0]));
    scene.wait_log("fim normal", secs(3.0));
    for line in scene.guardian_log() {
        assert!(
            line.pid == created[1] || line.awake <= ended.awake,
            "{line:?}"
        );
    }
    assert_eq!(scene.phases(), ["Opening", "Active", "Closed"]);
    scene.finish();
}

#[test]
fn not_protected_before_active() {
    let scene = Scene::new("nunca-ativo", "* ativo travar");
    let app = scene.app(&["ativo", "esperar 20000"]);
    scene.wait_app("aviso GuardianUnavailable", secs(10.0));
    assert!(app.is_alive());
    assert_eq!(scene.phases(), ["Opening", "Unprotected"]);
    assert_eq!(scene.app_said("chamada").len(), 2);
    assert_eq!(scene.created().len(), 2);
    assert_eq!(scene.app_said("aviso").len(), 1);
    assert_eq!(scene.living_guardians(), 0);
    drop(app);
    scene.finish();
}

/// O app cai logo depois de escrever `aceito`, antes de o Guardian ler.
fn accept_written_then_death(name: &str) {
    let scene = Scene::new(name, "1 ler atrasar 500");
    let mut app = scene.app(&["--morrer-depois=aceito", "ativo"]);
    app.wait(secs(10.0));
    let died = guardian::platform::awake_time().unwrap();
    let accepted = scene.wait_log("vigiando", secs(3.0)).awake;
    assert!(
        died < accepted,
        "o Guardian leu antes da morte: nada provado"
    );
    scene.wait_log("saída sem aviso", secs(3.0));
    assert_eq!(scene.phases(), ["Opening"]);
    scene.finish();
}

#[test]
fn accept_survives_app_death() {
    accept_written_then_death("aceito-sobrevive");
}

#[test]
fn death_before_accept_is_consumed() {
    accept_written_then_death("aceito-escrito");

    let scene = Scene::new("aceito-na-fila", "");
    let mut app = scene.app(&["--morrer-antes=aceito", "ativo"]);
    app.wait(secs(10.0));
    let guardian = scene.created()[0];
    eventually("o Guardian sair", secs(2.0), || {
        scene.living(guardian).is_none()
    });
    assert_eq!(scene.guardian_log().len(), 0);
    assert_eq!(scene.phases(), ["Opening"]);
    scene.finish();
}

#[test]
fn app_dies_before_active() {
    // Em todas as tentativas: se a primeira perder o prazo de 2 s da `Session`,
    // a segunda também precisa demorar a responder.
    let scene = Scene::new("morre-antes-do-ativo", "* ativo atrasar 1000");
    let mut app = scene.app(&["--morrer-depois=aceito", "ativo"]);
    app.wait(secs(10.0));
    scene.wait_log("saída sem aviso", secs(3.0));
    assert!(scene.log_has("ativo não entregue"));
    scene.finish();
}

#[test]
fn close_during_opening_cancels() {
    let waits = [
        ("1 pronto atrasar 4000", false),
        ("1 ativo atrasar 4000", true),
    ];
    let mut cases: Vec<_> = waits
        .into_iter()
        .map(|(script, accepted)| {
            thread::spawn(move || {
                let scene = Scene::new("fecha-abrindo", script);
                scene.run_app(&["esperar 600", "fechar"], secs(3.0));
                let closed = &scene.app_said("fechou")[0];
                assert!(field(closed, "ms") < 2000, "{closed:?}");
                let announced = format!("announced={accepted}");
                assert!(closed.text.contains(&announced), "{closed:?}");
                assert_eq!(scene.app_said("chamada").len(), 1);
                assert_eq!(scene.app_said("aviso").len(), 0);
                assert_eq!(scene.phases(), ["Opening", "Closed"]);
                eventually("nenhum Guardian vivo", secs(6.0), || {
                    scene.living_guardians() == 0
                });
                assert!(!scene.log_has("saída sem aviso"));
                assert_eq!(scene.log_has("fim normal"), accepted);
                scene.finish();
            })
        })
        .collect();
    // Esperando a trava de um Guardian anterior.
    cases.push(thread::spawn(|| {
        let scene = Scene::new("fecha-na-trava", "");
        scene.create_data();
        let lock = scene.data().join("guardian.lock");
        let held = lock::acquire(&lock, Duration::ZERO).unwrap().unwrap();
        scene.run_app(&["esperar 600", "fechar"], secs(3.0));
        assert_eq!(scene.app_said("chamada").len(), 0);
        assert_eq!(scene.app_said("aviso").len(), 0);
        assert_eq!(scene.phases(), ["Opening", "Closed"]);
        drop(held);
        scene.finish();
    }));
    for case in cases {
        case.join().unwrap();
    }
}

#[test]
fn late_active_after_close_is_ignored() {
    // Em todas as tentativas: se a primeira perder o prazo de 2 s da `Session`,
    // `ativo` também não pode chegar antes do fechamento na segunda.
    let scene = Scene::new("ativo-depois", "* ativo atrasar 1000");
    // Fecha entre `aceito` escrito e `ativo` recebido. Com um tempo fixo, um
    // Guardian que demorasse a nascer ainda não teria recebido `aceito`.
    scene.run_app(&["aceito", "fechar", "esperar 2000"], secs(6.0));
    assert_eq!(scene.phases(), ["Opening", "Closed"]);
    assert_eq!(scene.app_said("aviso").len(), 0);
    scene.wait_log("fim normal", secs(3.0));
    scene.finish();
}

#[test]
fn closing_instant_excludes_the_wait_to_write() {
    // C03 com processos de verdade: cada escrita espera 500 ms na thread dela.
    let scene = Scene::new("instante-do-aviso", "");
    scene.run_app(&["--escrita-atrasada=500", "ativo", "fechar"], secs(10.0));
    let asked = scene.app_said("fase=Closed").remove(0).awake;
    let written = scene.app_said("escreveu encerrando ").remove(0).text;
    let ticks: u64 = written.rsplit(' ').next().unwrap().parse().unwrap();
    let marked = Duration::from_nanos(ticks * 100);
    assert!(marked >= asked + secs(0.45), "{marked:?} e {asked:?}");
    scene.wait_log("fim normal", secs(2.0));
    scene.finish();
}

#[test]
fn never_two_guardians() {
    let scripts = [
        "1 pronto atrasar 3000",
        "1 ativo travar",
        "1 pronto sair",
        "* pronto travar",
    ];
    let cases = scripts.map(|script| {
        thread::spawn(move || {
            let scene = Scene::new("um-por-vez", script);
            scene.run_app(&["ativo", "fechar"], secs(12.0));
            assert_eq!(scene.created().len(), 2, "{script}");
            assert!(!scene.app_said("terminou").is_empty(), "{script}");
            // A ordem é conferida aqui e no fim de todos os testes.
            scene.assert_one_at_a_time();
            scene.finish();
        })
    });
    for case in cases {
        case.join().unwrap();
    }
}

#[test]
fn startup_tries_exactly_twice() {
    let absent = Scene::with("sem-executavel", |folder| {
        fs::write(folder.join(MARKER), "").unwrap();
        fs::write(folder.join(NO_GUARDIAN), "").unwrap();
    });
    let silent = Scene::new("dois-mudos", "* pronto travar");
    let second = Scene::new("so-o-segundo", "1 pronto sair");
    for (scene, created, phase) in [
        (absent, 0, "Unprotected"),
        (silent, 2, "Unprotected"),
        (second, 2, "Active"),
    ] {
        // A espera extra dá tempo para uma terceira tentativa aparecer.
        let app = scene.app(&["ativo", "vivos 3", "esperar 10000"]);
        let reached = format!("fase={phase}");
        scene.wait_app(&reached, secs(10.0));
        thread::sleep(secs(2.0));
        assert_eq!(scene.app_said("chamada").len(), 2, "{phase}");
        assert_eq!(scene.created().len(), created, "{phase}");
        let warnings = scene.app_said("aviso GuardianUnavailable").len();
        assert_eq!(warnings, usize::from(phase == "Unprotected"));
        assert!(app.is_alive());
        drop(app);
        scene.finish();
    }
}

#[test]
fn script_applies_to_one_attempt() {
    let scene = Scene::new("roteiro", "1 pronto sair");
    scene.run_app(&["ativo", "fechar"], secs(8.0));
    let attempts = fs::read_to_string(scene.data().join("tentativas.txt")).unwrap();
    let attempts: Vec<u32> = attempts.lines().map(|l| l.parse().unwrap()).collect();
    assert_eq!(attempts, scene.created());
    assert_eq!(attempts.len(), 2);
    assert_eq!(scene.phases(), ["Opening", "Active", "Closed"]);
    scene.finish();
}

// ------------------------------------------------------------ canal e prazos

#[test]
fn full_channel_does_not_block() {
    let scene = Scene::new("canal-cheio", "1 ler#2 travar");
    scene.run_app(&["ativo", "encher 500", "fechar"], secs(10.0));
    let filled = &scene.app_said("encheu")[0];
    assert!(
        field(filled, "maior_us") < 100_000,
        "alive prendeu: {filled:?}"
    );
    let closed = &scene.app_said("fechou")[0];
    assert!(closed.text.contains("announced=false"), "{closed:?}");
    let ms = field(closed, "ms");
    assert!((900..4000).contains(&ms), "{closed:?}");
    scene.finish();
}

#[test]
fn undelivered_notice_is_logged() {
    let scene = Scene::new("nao-entregue", "1 ler#2 travar");
    scene.run_app(&["ativo", "encher 500", "fechar"], secs(10.0));
    scene.wait_log("saída sem aviso", secs(3.0));
    assert!(!scene.log_has("fim normal"));
    scene.finish();
}

#[test]
fn unsent_alive_is_replaced() {
    let scene = Scene::new("sinal-novo", "1 ler#2 atrasar 21000");
    scene.run_app(&["ativo", "encher 300", "vivos 26", "fechar"], secs(40.0));
    let filled = scene.app_said("encheu").remove(0);
    // Só são anotados os sinais gerados depois de o canal encher.
    let first = scene.app_said("entregue vivo").remove(0);
    let blocked = first.awake - filled.awake;
    assert!(
        blocked > secs(18.0),
        "o canal não estava cheio: {blocked:?}"
    );
    assert!(field(&first, "idade_ms") <= 3000, "{first:?}");
    scene.finish();
}

#[test]
fn wait_keeps_channel_open() {
    let scene = Scene::new("espera", "");
    scene.run_app(&["ativo", "vivos 20", "fechar"], secs(30.0));
    assert_eq!(scene.phases(), ["Opening", "Active", "Closed"]);
    scene.wait_log("fim normal", secs(3.0));
    assert!(!scene.log_has("travado"));
    scene.finish();
}

#[test]
fn hung_after_closing_is_logged() {
    let scene = Scene::new("trava-ao-fechar", "");
    let app = scene.app(&["ativo", "vivos 1", "fechar", "travar"]);
    let closing = scene.wait_log("encerrando", secs(8.0)).awake;
    let hung = scene.wait_log("travado ao fechar", secs(18.0)).awake;
    let waited = hung - closing;
    assert!(waited > secs(14.9) && waited < secs(17.0), "{waited:?}");
    assert!(app.is_alive(), "nesta parte o Guardian só anota");
    drop(app);
    scene.wait_log("fim normal", secs(3.0));
    scene.finish();
}

#[test]
fn hung_app_is_logged_and_left_alone() {
    let scene = Scene::new("travado", "");
    let app = scene.app(&["ativo", "vivos 1", "travar"]);
    let hung = scene.wait_log("travado sem_sinal_ms=", secs(25.0));
    let silence = field(&hung, "sem_sinal_ms");
    assert!((15_000..17_000).contains(&silence), "{hung:?}");
    assert!(app.is_alive(), "nesta parte o Guardian só anota");
    drop(app);
    scene.wait_log("saída sem aviso", secs(3.0));
    scene.finish();
}

#[test]
fn app_exit_is_measured_alone() {
    let scene = Scene::new("saida-do-app", "1 agir atrasar 3000");
    let mut app = scene.app(&["ativo", "fechar"]);
    scene.wait_app("fechou", secs(5.0));
    let (code, waited) = app.wait(secs(3.0));
    assert_eq!(code, 0);
    assert!(waited < secs(1.0), "{waited:?}");
    assert_eq!(scene.living_guardians(), 1, "o Guardian deveria continuar");
    scene.finish();
}

#[test]
fn clean_close_is_always_announced() {
    let normal = |scene: &Scene| {
        let log = scene.guardian_log();
        let count = |text: &str| log.iter().filter(|line| line.text == text).count();
        (count("fim normal"), count("saída sem aviso"))
    };
    // 100 seguidos, e mais 100 com a escrita atrasada, em 5 filas de 20.
    let mut lanes = vec![(100, "--escrita-atrasada=0")];
    lanes.extend([(20, "--escrita-atrasada=500"); 5]);
    let lanes: Vec<_> = lanes
        .into_iter()
        .map(|(times, delay)| {
            thread::spawn(move || {
                let scene = Scene::new("sempre-avisa", "");
                for _ in 0..times {
                    scene.run_app(&[delay, "ativo", "fechar"], secs(15.0));
                }
                eventually("todos os fins", secs(5.0), || normal(&scene).0 == times);
                assert_eq!(normal(&scene), (times, 0));
                scene.finish();
            })
        })
        .collect();
    for lane in lanes {
        lane.join().unwrap();
    }
}

// ----------------------------------------------------------- instância única

/// Um app que deve ser recusado: roda até o fim e devolve o aviso mostrado.
/// Aqui dá para ler a saída, porque nenhum Guardian é criado para herdá-la.
fn refused(command: &mut Command, code: i32) -> String {
    let mut app = Owned::spawn(command.stdout(Stdio::piped()));
    assert_eq!(app.wait(secs(5.0)).0, code);
    let mut shown = String::new();
    let mut output = app.0.stdout.take().unwrap();
    output.read_to_string(&mut shown).unwrap();
    shown
}

const ALREADY_OPEN: &str = "O Dark Liquid Glass já está aberto.";

#[test]
fn second_instance_has_no_effect() {
    let scene = Scene::new("segunda", "");
    scene.create_data();
    let files = ["failures.txt", "record.txt", "estado.txt"].map(|name| scene.data().join(name));
    for file in &files {
        fs::write(file, format!("conteúdo de {}", file.display())).unwrap();
    }
    let before = files.each_ref().map(|file| fs::read(file).unwrap());
    let first = scene.app(&["ativo", "vivos 30"]);
    scene.wait_app("fase=Active", secs(5.0));
    let app = scene.root.join(APP);
    let shown = refused(scene.command(&app).args(["ativo", "fechar"]), 0);
    assert_eq!(shown.trim_end(), ALREADY_OPEN);
    assert!(first.is_alive());
    assert_eq!(scene.created().len(), 1);
    assert_eq!(files.each_ref().map(|file| fs::read(file).unwrap()), before);
    drop(first);
    scene.finish();
}

#[test]
fn second_instance_with_different_environment() {
    let scene = Scene::new("outro-ambiente", "");
    let first = scene.app(&["ativo", "vivos 30"]);
    scene.wait_app("fase=Active", secs(5.0));
    let app = scene.root.join(APP);
    let elsewhere = scene.root.join("controle").join("TMP");
    let mut second = scene.command(&app);
    second
        .env("USERPROFILE", &elsewhere)
        .env("LOCALAPPDATA", &elsewhere)
        .args(["ativo", "fechar"]);
    assert_eq!(refused(&mut second, 0).trim_end(), ALREADY_OPEN);

    let ask = |change: &dyn Fn(&mut Command)| {
        let mut command = scene.command(&app);
        change(command.arg("pasta-real"));
        refused(&mut command, 0)
    };
    let normal = ask(&|_| {});
    let changed = ask(&|command| {
        command.env("USERPROFILE", &elsewhere);
        command.env("LOCALAPPDATA", &elsewhere);
    });
    assert_eq!(normal, changed);
    drop(first);
    scene.finish();
}

#[test]
fn user_folder_ignores_environment() {
    let expected = real_folder().display().to_string();
    let scene = Scene::new("ambiente", "");
    let elsewhere = scene.root.join("controle").join("TMP");
    type Change<'a> = &'a dyn Fn(&mut Command);
    let changes: [(&str, Change); 5] = [
        ("USERPROFILE", &|c| {
            c.env("USERPROFILE", &elsewhere);
        }),
        ("LOCALAPPDATA", &|c| {
            c.env("LOCALAPPDATA", &elsewhere);
        }),
        ("as duas", &|c| {
            c.env("USERPROFILE", &elsewhere);
            c.env("LOCALAPPDATA", &elsewhere);
        }),
        ("sem as duas", &|c| {
            c.env_remove("USERPROFILE");
            c.env_remove("LOCALAPPDATA");
        }),
        ("vazio", &|c| {
            c.env_clear();
        }),
    ];
    for (name, change) in changes {
        let mut command = scene.command(&scene.root.join(APP));
        change(command.arg("pasta-real"));
        assert_eq!(refused(&mut command, 0).trim_end(), expected, "{name}");
    }
    assert!(!scene.data().exists());
    scene.finish();
}

#[test]
fn lock_released_after_kill() {
    let scene = Scene::new("trava-solta", "1 agir atrasar 3000");
    let mut app = scene.app(&["ativo", "vivos 30"]);
    scene.wait_app("fase=Active", secs(5.0));
    let instance = scene.data().join("instance.lock");
    assert!(lock::acquire(&instance, Duration::ZERO).unwrap().is_none());
    app.kill();
    assert!(lock::acquire(&instance, secs(1.0)).unwrap().is_some());
    assert_eq!(scene.living_guardians(), 1, "o Guardian deveria continuar");
    scene.finish();
}

// ------------------------------------------------------- pasta inutilizável

#[test]
fn unusable_folder_does_not_open() {
    let scene = Scene::new("sem-pasta", "");
    let app = scene.root.join(APP);
    let steps = ["ativo", "fechar"];

    let shown = refused(scene.command(&app).arg("--sem-perfil").args(steps), 1);
    assert!(shown.contains("perfil"), "{shown}");
    assert!(!scene.data().exists());

    let missing = r"--pasta=ausente\AppData\Local\dados";
    let shown = refused(scene.command(&app).arg(missing).args(steps), 1);
    assert!(shown.contains("não existe"), "{shown}");

    // Sem permissão para criar nada dentro dela (`*S-1-1-0`: todos).
    scene.create_data();
    let icacls = |args: &[&str]| {
        let mut command = Command::new("icacls");
        let status = command.arg(scene.data()).args(args).stdout(Stdio::null());
        assert!(status.status().unwrap().success());
    };
    icacls(&["/deny", "*S-1-1-0:(WD,AD)"]);
    let shown = refused(scene.command(&app).args(steps), 1);
    icacls(&["/remove:d", "*S-1-1-0"]);
    assert!(shown.contains("instance.lock"), "{shown}");
    assert_eq!(fs::read_dir(scene.data()).unwrap().count(), 0);
    scene.finish();
}

#[test]
fn redirected_folder_is_refused() {
    let scene = Scene::with("juncao", |folder| {
        fs::write(folder.join(MARKER), "").unwrap();
        fs::create_dir(folder.join("destino")).unwrap();
    });
    let made = Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .args([scene.data(), scene.root.join("destino")])
        .stdout(Stdio::null())
        .status();
    assert!(made.unwrap().success());
    let app = scene.root.join(APP);
    let shown = refused(scene.command(&app).args(["ativo", "fechar"]), 1);
    assert!(shown.contains("atalho para outro lugar"), "{shown}");
    // O fim da cena confere que nada apareceu em `destino`.
    scene.finish();
}

#[test]
fn exit_waits_for_notice() {
    let scene = Scene::new("aviso", "");
    let mut command = scene.command(&scene.root.join(APP));
    command.args(["--aviso-espera", "--sem-perfil", "ativo"]);
    let mut app = Direct::spawn(&mut command);
    let shown = app.lines.recv_timeout(secs(3.0)).unwrap();
    assert!(shown.starts_with("O Dark Liquid Glass não pode abrir"));
    thread::sleep(secs(1.0));
    assert!(app.process.is_alive(), "saiu antes da resposta");
    app.send("ok\n");
    assert_eq!(app.process.wait(secs(2.0)).0, 1);
    scene.finish();
}

#[test]
fn nothing_written_outside_test_dir() {
    // Um ciclo de cada: fechamento, morte, tentativas perdidas e recusa. A
    // conferência está em finish(), que todos os outros testes também chamam.
    let scene = Scene::new("nada-fora", "1 pronto sair");
    scene.run_app(&["ativo", "vivos 3", "fechar"], secs(12.0));
    let mut app = scene.app(&["ativo", "vivos 30"]);
    eventually("segunda sessão", secs(6.0), || {
        scene.app_said("fase=Active").len() == 2
    });
    let exe = scene.root.join(APP);
    refused(scene.command(&exe).args(["ativo"]), 0);
    app.kill();
    scene.wait_log("saída sem aviso", secs(3.0));
    scene.finish();
}

// ---------------------------------------------------------------- vigilância

/// `vigiar-pastas.ps1` olhando uma pasta de cenas e o papel da pasta real.
struct Watcher {
    process: Direct,
}

impl Watcher {
    fn start(scenes: &Path, real: &Path) -> Self {
        let script = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scripts/poc/2.2/vigiar-pastas.ps1")
            .canonicalize()
            .unwrap();
        // O PowerShell não aceita o prefixo `\\?\` do caminho canônico.
        let script = script.to_str().unwrap().trim_start_matches(r"\\?\");
        let mut command = Command::new("powershell.exe");
        command
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", script])
            .arg("-Cenas")
            .arg(scenes)
            .arg("-Real")
            .arg(real)
            .stderr(Stdio::null());
        let process = Direct::spawn(&mut command);
        process.expect("pronto", secs(30.0));
        Self { process }
    }

    /// Encerra a vigilância: código de saída e o que ela acusou.
    fn end(mut self) -> (i32, Vec<String>) {
        self.process.send("fim\n");
        let (code, _) = self.process.process.wait(secs(30.0));
        (code, self.process.lines.iter().collect())
    }
}

/// Uma cena já montada, com `controle`, e o papel da pasta real, que ainda não
/// existe.
fn watched_folders(name: &str) -> (PathBuf, PathBuf, PathBuf) {
    let folder = workspace("negativos").join(unique(name));
    let scenes = folder.join("cenas");
    let scene = scenes.join("cena-1");
    fs::create_dir_all(scene.join("controle").join("TMP")).unwrap();
    fs::write(scene.join(APP), "app").unwrap();
    fs::create_dir(folder.join("produto")).unwrap();
    (scenes, scene, folder.join("produto").join("guardian-lab"))
}

fn accused(lines: &[String], path: &str) -> bool {
    lines
        .iter()
        .any(|line| line.starts_with("violação") && line.contains(path))
}

#[test]
fn watcher_ignores_only_the_data_folder() {
    let (scenes, scene, real) = watched_folders("vigia-dados");
    let watcher = Watcher::start(&scenes, &real);
    fs::create_dir(scene.join("dados")).unwrap();
    for text in ["a", "b", "c"] {
        fs::write(scene.join("dados").join("novo"), text).unwrap();
        fs::rename(
            scene.join("dados").join("novo"),
            scene.join("dados").join("estado.txt"),
        )
        .unwrap();
    }
    // Uma cena montada fora e trazida pronta também não é violação.
    let ready = scenes.with_file_name("pronta");
    fs::create_dir_all(ready.join("controle")).unwrap();
    fs::write(ready.join(APP), "app").unwrap();
    fs::rename(&ready, scenes.join("cena-2")).unwrap();
    let (code, lines) = watcher.end();
    assert_eq!((code, lines), (0, vec!["resultado: limpo".to_owned()]));

    let watcher = Watcher::start(&scenes, &real);
    fs::create_dir(scene.join("dados-2")).unwrap();
    fs::write(scene.join(APP), "mudou").unwrap();
    let (code, lines) = watcher.end();
    assert_eq!(code, 1, "{lines:?}");
    assert!(accused(&lines, r"cena-1\dados-2"), "{lines:?}");
    assert!(accused(&lines, APP), "{lines:?}");
}

#[test]
fn watcher_ignores_dados_only_if_it_is_a_folder() {
    type Case<'a> = (&'a str, &'a dyn Fn(&Path));
    let cases: [Case; 3] = [
        ("arquivo", &|dados| fs::write(dados, "x").unwrap()),
        // O que existe no fim é uma pasta, mas o que veio antes não era.
        ("arquivo-trocado-por-pasta", &|dados| {
            fs::write(dados, "x").unwrap();
            fs::remove_file(dados).unwrap();
            fs::create_dir(dados).unwrap();
        }),
        // Sumiu antes da conferência: não dá mais para saber o que era.
        ("sumiu", &|dados| {
            fs::create_dir(dados).unwrap();
            fs::remove_dir(dados).unwrap();
        }),
    ];
    let results = cases.map(|(name, change)| {
        let (scenes, scene, real) = watched_folders(name);
        let watcher = Watcher::start(&scenes, &real);
        change(&scene.join("dados"));
        let (code, lines) = watcher.end();
        (name, code, accused(&lines, r"cena-1\dados"))
    });
    let expected = cases.map(|(name, _)| (name, 1, true));
    assert_eq!(results, expected);
}

#[test]
fn watcher_accepts_only_folders_among_the_scenes() {
    // C04: na raiz só cabem cenas, que são pastas.
    let (scenes, _, real) = watched_folders("vigia-raiz");
    let watcher = Watcher::start(&scenes, &real);
    fs::write(scenes.join("solto.txt"), "x").unwrap();
    let (code, lines) = watcher.end();
    assert_eq!(code, 1, "{lines:?}");
    assert!(accused(&lines, r"cenas\solto.txt"), "{lines:?}");

    // Sumiu antes da conferência: não dá mais para saber se era pasta.
    let watcher = Watcher::start(&scenes, &real);
    fs::create_dir(scenes.join("passou")).unwrap();
    fs::remove_dir(scenes.join("passou")).unwrap();
    let (code, lines) = watcher.end();
    assert_eq!(code, 1, "{lines:?}");
    let created = |line: &String| line.starts_with("violação Created") && line.contains("passou");
    assert!(lines.iter().any(created), "{lines:?}");
}

#[test]
fn watcher_ignores_a_late_folder_date() {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;

    // O Windows grava a data de uma pasta com atraso, às vezes depois de a cena
    // já estar no lugar. Sem nada criado dentro dela, não é violação.
    let (scenes, scene, real) = watched_folders("vigia-data");
    let watcher = Watcher::start(&scenes, &real);
    fs::OpenOptions::new()
        .write(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(scene.join("controle"))
        .unwrap()
        .set_modified(std::time::SystemTime::UNIX_EPOCH + secs(1e9))
        .unwrap();
    let (code, lines) = watcher.end();
    assert_eq!((code, lines), (0, vec!["resultado: limpo".to_owned()]));
}

#[test]
fn watcher_sees_transient_write() {
    let (scenes, scene, real) = watched_folders("vigia-passageira");
    let watched = Watched::new(vec![scenes.clone()]);
    let watcher = Watcher::start(&scenes, &real);
    for folder in [scene.clone(), scene.join("controle").join("TMP")] {
        let transient = folder.join("passageiro.txt");
        fs::write(&transient, "x").unwrap();
        fs::remove_file(&transient).unwrap();
    }
    assert_eq!(watched.changes(), Vec::<String>::new(), "antes = depois");
    let (code, lines) = watcher.end();
    assert_eq!(code, 1, "{lines:?}");
    assert!(accused(&lines, r"cena-1\passageiro.txt"), "{lines:?}");
    assert!(accused(&lines, r"TMP\passageiro.txt"), "{lines:?}");
}

#[test]
fn watcher_detects_rename() {
    let (scenes, scene, real) = watched_folders("vigia-renomeia");
    let watched = Watched::new(vec![scenes.clone()]);
    let watcher = Watcher::start(&scenes, &real);
    fs::rename(scene.join(APP), scene.join("outro-nome.exe")).unwrap();
    fs::rename(scene.join("outro-nome.exe"), scene.join(APP)).unwrap();
    assert_eq!(watched.changes(), Vec::<String>::new(), "antes = depois");
    let (code, lines) = watcher.end();
    assert_eq!(code, 1, "{lines:?}");
    assert!(accused(&lines, "outro-nome.exe"), "{lines:?}");
}

#[test]
fn watcher_guards_the_real_folder() {
    let (scenes, _, real) = watched_folders("vigia-real");
    // Ainda não existe: basta aparecer.
    let watcher = Watcher::start(&scenes, &real);
    fs::write(real.with_file_name("vizinho.txt"), "não é da pasta").unwrap();
    fs::create_dir(&real).unwrap();
    let (code, lines) = watcher.end();
    assert_eq!(code, 1, "{lines:?}");
    assert!(accused(&lines, "guardian-lab"), "{lines:?}");
    assert!(!accused(&lines, "vizinho"), "{lines:?}");

    // Já existe: tudo dentro dela conta, inclusive uma pasta `dados`.
    let watcher = Watcher::start(&scenes, &real);
    fs::create_dir(real.join("dados")).unwrap();
    let (code, lines) = watcher.end();
    assert_eq!(code, 1, "{lines:?}");
    assert!(accused(&lines, r"guardian-lab\dados"), "{lines:?}");
}
