//! Guardian: contrato e lógica comuns ao app e ao processo que o vigia.
//!
//! O app cria o Guardian e conversa com ele por stdin e stdout. Nesta parte
//! (2.2, parte 1), o Guardian só observa e anota: não encerra nem restaura.

pub mod lock;
pub mod platform;
pub mod protocol;
pub mod session;
pub mod watch;

pub use session::{Closed, Moment, Notice, Phase, Session};
pub use watch::{Step, run};

use std::fmt;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Final fixo do caminho, dentro de `AppData\Local` do perfil (D18).
const DATA_FOLDER: [&str; 2] = ["com.darkliquidglass.windows", "guardian-lab"];

/// Quanto o app tenta a trava antes de concluir que já está aberto: o Windows
/// pode demorar a soltar a de um processo que acabou de morrer.
const INSTANCE_WAIT: Duration = Duration::from_secs(1);

/// Pasta de dados: travas, log e, nas próximas partes, estado e registro.
#[derive(Debug, Clone)]
pub struct Dirs {
    /// Precisa existir; nunca é criada.
    base: PathBuf,
    root: PathBuf,
}

/// Por que a pasta de dados não pode ser usada (D16).
#[derive(Debug)]
pub enum DirsError {
    NoProfile(io::Error),
    BaseMissing(PathBuf),
    /// A pasta, ou algo dentro dela, é uma junção ou um link (A17).
    Redirected(PathBuf),
    Io(PathBuf, io::Error),
}

impl fmt::Display for DirsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoProfile(error) => {
                write!(f, "o Windows não informou a pasta do perfil ({error})")
            }
            Self::BaseMissing(path) => write!(f, "a pasta não existe: {}", path.display()),
            Self::Redirected(path) => {
                write!(f, "é um atalho para outro lugar: {}", path.display())
            }
            Self::Io(path, error) => write!(f, "{error}: {}", path.display()),
        }
    }
}

impl std::error::Error for DirsError {}

impl Dirs {
    /// A pasta real deste usuário. Só calcula o caminho.
    pub fn for_user() -> Result<Self, DirsError> {
        let profile = platform::user_profile().map_err(DirsError::NoProfile)?;
        let base = profile.join("AppData").join("Local");
        let root = base.join(DATA_FOLDER[0]).join(DATA_FOLDER[1]);
        Ok(Self { base, root })
    }

    /// Uma pasta qualquer. Só os executáveis de teste usam (D19).
    pub fn from_root(root: &Path) -> Self {
        Self {
            base: root.parent().unwrap_or(root).to_path_buf(),
            root: root.to_path_buf(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn instance_lock(&self) -> PathBuf {
        self.root.join("instance.lock")
    }

    pub fn guardian_lock(&self) -> PathBuf {
        self.root.join("guardian.lock")
    }

    pub fn log(&self) -> PathBuf {
        self.root.join("guardian.log")
    }

    /// Cria o que faltar abaixo da base e confere o resultado. Só o app chama.
    pub fn prepare(&self) -> Result<(), DirsError> {
        if !self.base.is_dir() {
            return Err(DirsError::BaseMissing(self.base.clone()));
        }
        let missing = self
            .root
            .strip_prefix(&self.base)
            .unwrap_or(Path::new(""))
            .iter();
        let mut path = self.base.clone();
        for part in missing {
            path.push(part);
            match fs::create_dir(&path) {
                Err(error) if error.kind() != io::ErrorKind::AlreadyExists => {
                    return Err(DirsError::Io(path, error));
                }
                _ => {}
            }
        }
        self.verify()
    }

    /// Confere, sem criar nada, que a pasta existe e que nem ela nem o que há
    /// dentro dela leva a outro lugar.
    pub fn verify(&self) -> Result<(), DirsError> {
        let failed = |error| DirsError::Io(self.root.clone(), error);
        // `is_symlink` também reconhece junções no Windows.
        if fs::symlink_metadata(&self.root)
            .map_err(failed)?
            .is_symlink()
        {
            return Err(DirsError::Redirected(self.root.clone()));
        }
        for entry in fs::read_dir(&self.root).map_err(failed)? {
            let entry = entry.map_err(failed)?;
            if entry.file_type().map_err(failed)?.is_symlink() {
                return Err(DirsError::Redirected(entry.path()));
            }
        }
        Ok(())
    }
}

/// Por que o app não vai abrir.
#[derive(Debug)]
pub enum Refusal {
    AlreadyOpen,
    Unusable(DirsError),
}

impl Refusal {
    pub fn message(&self) -> String {
        match self {
            Self::AlreadyOpen => "O Dark Liquid Glass já está aberto.".to_owned(),
            Self::Unusable(error) => format!(
                "O Dark Liquid Glass não pode abrir, porque a pasta de dados dele não está \
                 disponível.\n\nMotivo: {error}\n\nNada foi alterado."
            ),
        }
    }

    /// Mostra o aviso, espera a resposta e devolve o código de saída. `show`
    /// precisa bloquear: o processo termina logo depois, e o aviso sumiria.
    pub fn refuse(self, show: impl FnOnce(&str)) -> i32 {
        show(&self.message());
        match self {
            Self::AlreadyOpen => 0,
            Self::Unusable(_) => 1,
        }
    }
}

/// Primeira coisa que o app faz: garante a pasta de dados e a instância única.
///
/// O app é a única instância enquanto o `File` devolvido existir.
pub fn claim_instance(dirs: Result<Dirs, DirsError>) -> Result<(Dirs, File), Refusal> {
    let dirs = dirs.map_err(Refusal::Unusable)?;
    dirs.prepare().map_err(Refusal::Unusable)?;
    let path = dirs.instance_lock();
    match lock::acquire(&path, INSTANCE_WAIT) {
        Ok(Some(lock)) => Ok((dirs, lock)),
        Ok(None) => Err(Refusal::AlreadyOpen),
        Err(error) => Err(Refusal::Unusable(DirsError::Io(path, error))),
    }
}

/// Prazo medido só com o PC acordado, como todos os do Guardian.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Deadline(Option<Duration>);

impl Deadline {
    pub fn after(wait: Duration) -> Self {
        Self(platform::awake_time().ok().map(|now| now + wait))
    }

    /// Quanto falta; zero se venceu. Sem relógio, o prazo já nasce vencido:
    /// desistir é sempre o lado seguro.
    pub fn left(&self) -> Duration {
        match (self.0, platform::awake_time()) {
            (Some(end), Ok(now)) => end.saturating_sub(now),
            _ => Duration::ZERO,
        }
    }
}

/// Converte a unidade do relógio do Windows (100 ns) em `Duration`.
pub(crate) fn ticks(value: u64) -> Duration {
    Duration::new(value / 10_000_000, (value % 10_000_000) as u32 * 100)
}

#[cfg(test)]
pub(crate) mod testing {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// Pasta nova e descartável dentro de `target/`, uma por chamada.
    pub fn folder(name: &str) -> PathBuf {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let exe = std::env::current_exe().unwrap();
        let target = exe
            .ancestors()
            .find(|path| path.file_name().is_some_and(|name| name == "target"))
            .expect("os testes rodam dentro de target/");
        let folder = target.join("tmp").join("unidade").join(format!(
            "{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::process::Command;

    fn junction(link: &Path, target: &Path) {
        let status = Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([link, target])
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(status.success());
    }

    #[test]
    fn user_folder_is_profile_plus_fixed_end() {
        let profile = PathBuf::from(std::env::var_os("USERPROFILE").unwrap());
        assert_eq!(
            Dirs::for_user().unwrap().root(),
            profile.join(r"AppData\Local\com.darkliquidglass.windows\guardian-lab")
        );
    }

    #[test]
    fn prepare_creates_only_below_the_base() {
        let base = testing::folder("dirs");
        let dirs = Dirs::from_root(&base.join("dados"));
        assert!(dirs.verify().is_err(), "verify não cria nada");
        assert!(!dirs.root().exists());
        dirs.prepare().unwrap();
        dirs.prepare().unwrap();
        dirs.verify().unwrap();
        assert!(dirs.root().is_dir());

        let lost = Dirs::from_root(&base.join("ausente").join("dados"));
        assert!(matches!(lost.prepare(), Err(DirsError::BaseMissing(_))));
        assert!(!base.join("ausente").exists());
    }

    #[test]
    fn junctions_are_refused() {
        let base = testing::folder("juncao");
        let target = base.join("destino");
        fs::create_dir(&target).unwrap();
        junction(&base.join("dados"), &target);
        let redirected = Dirs::from_root(&base.join("dados"));
        assert!(matches!(
            redirected.prepare(),
            Err(DirsError::Redirected(_))
        ));

        let dirs = Dirs::from_root(&base.join("dados-com-link"));
        dirs.prepare().unwrap();
        junction(&dirs.log(), &target);
        assert!(matches!(dirs.prepare(), Err(DirsError::Redirected(_))));
        assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
    }

    #[test]
    fn second_instance_exits_with_zero_and_first_keeps_the_lock() {
        let dirs = Dirs::from_root(&testing::folder("instancia").join("dados"));
        let first = claim_instance(Ok(dirs.clone())).unwrap();
        let refusal = claim_instance(Ok(dirs.clone())).unwrap_err();
        assert!(matches!(refusal, Refusal::AlreadyOpen));
        let mut shown = String::new();
        assert_eq!(refusal.refuse(|text| shown = text.to_owned()), 0);
        assert_eq!(shown, "O Dark Liquid Glass já está aberto.");
        drop(first);
        assert!(claim_instance(Ok(dirs)).is_ok());
    }

    #[test]
    fn unusable_folder_is_refused_with_its_reason() {
        let missing = io::Error::from_raw_os_error(2);
        let refusal = claim_instance(Err(DirsError::NoProfile(missing))).unwrap_err();
        let mut shown = String::new();
        assert_eq!(refusal.refuse(|text| shown = text.to_owned()), 1);
        assert!(shown.contains("não pode abrir"), "{shown}");
        assert!(shown.contains("perfil"), "{shown}");
    }

    #[test]
    fn ticks_keep_every_unit() {
        assert_eq!(ticks(12_345_678), Duration::from_nanos(1_234_567_800));
        assert_eq!(ticks(u64::MAX).as_nanos(), u128::from(u64::MAX) * 100);
    }
}
