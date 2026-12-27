//! Arquivo-marca e roteiro dos executáveis de teste (D19 e D23).
//!
//! O `guardian.exe` não compila este módulo: nele não há como pedir atraso,
//! travamento ou outra pasta.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use guardian::Step;

/// Precisa estar ao lado do executável. Só os testes o criam.
const MARKER: &str = "pasta-descartavel.teste";

/// Saídas próprias dos executáveis de teste, longe das do Guardian.
pub const NO_MARKER: u8 = 90;
const LEFT_ON_PURPOSE: i32 = 93;

/// "Travar" tem fim, para um teste interrompido não deixar processos para
/// sempre. É muito mais do que qualquer prazo testado.
pub const FOREVER: Duration = Duration::from_secs(120);

/// Pasta do executável, se for descartável, e o texto do roteiro.
pub fn disposable_folder() -> Option<(PathBuf, String)> {
    let exe = std::env::current_exe().ok()?;
    let folder = exe.parent()?.to_path_buf();
    let script = fs::read_to_string(folder.join(MARKER)).ok()?;
    Some((folder, script))
}

/// Uma linha: `<tentativa ou *> <passo>[#n] <ação>`, em que `#n` é a n-ésima
/// vez que o passo acontece; sem ele, a primeira.
struct Order {
    attempt: Option<usize>,
    step: Step,
    nth: usize,
    action: Action,
}

#[derive(Clone, Copy)]
enum Action {
    Delay(Duration),
    Hang,
    Leave,
}

pub struct Script {
    orders: Vec<Order>,
    attempt: usize,
    /// Os passos que já aconteceram, em ordem.
    seen: Mutex<Vec<Step>>,
}

impl Script {
    /// Com roteiro, cada processo anota o seu PID em `tentativas.txt`; a
    /// quantidade de linhas diz qual tentativa ele é.
    ///
    /// Um roteiro que não dá para entender derruba o processo: o teste está
    /// errado e não pode passar por acaso.
    pub fn load(text: &str, data: &Path) -> Self {
        let orders: Vec<_> = text
            .lines()
            .map(|line| parse(line).unwrap_or_else(|| panic!("roteiro inválido: {line}")))
            .collect();
        let attempt = if orders.is_empty() {
            0
        } else {
            let path = data.join("tentativas.txt");
            let mut file = File::options()
                .create(true)
                .append(true)
                .open(&path)
                .expect("o teste precisa criar a pasta de dados antes");
            writeln!(file, "{}", std::process::id()).expect("tentativas.txt");
            let attempts = fs::read_to_string(&path).expect("tentativas.txt");
            attempts.lines().count()
        };
        Self {
            orders,
            attempt,
            seen: Mutex::new(Vec::new()),
        }
    }

    pub fn reach(&self, step: Step) {
        let nth = {
            let mut seen = self.seen.lock().expect("roteiro");
            seen.push(step);
            seen.iter().filter(|other| **other == step).count()
        };
        let order = self.orders.iter().find(|order| {
            order.step == step
                && order.nth == nth
                && order.attempt.is_none_or(|attempt| attempt == self.attempt)
        });
        match order.map(|order| order.action) {
            None => {}
            Some(Action::Delay(time)) => thread::sleep(time),
            Some(Action::Hang) => thread::sleep(FOREVER),
            Some(Action::Leave) => std::process::exit(LEFT_ON_PURPOSE),
        }
    }
}

fn parse(line: &str) -> Option<Order> {
    let mut words = line.split(' ');
    let attempt = match words.next()? {
        "*" => None,
        number => Some(number.parse().ok()?),
    };
    let (step, nth) = match words.next()? {
        word if word.contains('#') => {
            let (step, nth) = word.split_once('#')?;
            (step, nth.parse().ok()?)
        }
        step => (step, 1),
    };
    let step = match step {
        "pronto" => Step::Ready,
        "ativo" => Step::Active,
        "ler" => Step::Read,
        "agir" => Step::Act,
        _ => return None,
    };
    let action = match (words.next()?, words.next()) {
        ("atrasar", Some(millis)) => Action::Delay(Duration::from_millis(millis.parse().ok()?)),
        ("travar", None) => Action::Hang,
        ("sair", None) => Action::Leave,
        _ => return None,
    };
    words.next().is_none().then_some(Order {
        attempt,
        step,
        nth,
        action,
    })
}
