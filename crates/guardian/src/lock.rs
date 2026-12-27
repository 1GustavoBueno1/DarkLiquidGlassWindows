//! Trava por arquivo: instância única do app e Guardian único (seção 3.1).
//!
//! O que vale é a trava, não a existência do arquivo, que nunca é apagado. O
//! Windows a solta quando o processo termina, mesmo se for morto.

use std::fs::{File, TryLockError};
use std::io;
use std::path::Path;
use std::thread;
use std::time::Duration;

use crate::Deadline;

/// Intervalo entre duas tentativas.
const RETRY: Duration = Duration::from_millis(25);

/// Tranca o arquivo, tentando por até `wait`. `None`: outro processo o tem.
///
/// A trava dura enquanto o `File` devolvido existir.
pub fn acquire(path: &Path, wait: Duration) -> io::Result<Option<File>> {
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    let deadline = Deadline::after(wait);
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(Some(file)),
            Err(TryLockError::WouldBlock) => {
                let left = deadline.left();
                if left.is_zero() {
                    return Ok(None);
                }
                thread::sleep(left.min(RETRY));
            }
            Err(TryLockError::Error(error)) => return Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn lock_second_is_refused() {
        let path = crate::testing::folder("lock").join("a.lock");
        let first = acquire(&path, Duration::ZERO).unwrap();
        assert!(first.is_some());

        let started = Instant::now();
        assert!(
            acquire(&path, Duration::from_millis(300))
                .unwrap()
                .is_none()
        );
        assert!(started.elapsed() >= Duration::from_millis(250));

        drop(first);
        assert!(acquire(&path, Duration::ZERO).unwrap().is_some());
    }

    #[test]
    fn lock_error_is_not_a_busy_lock() {
        let path = crate::testing::folder("lock-erro")
            .join("ausente")
            .join("a.lock");
        assert!(acquire(&path, Duration::ZERO).is_err());
    }
}
