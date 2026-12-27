//! Adaptador do Windows: o único lugar do projeto com `unsafe`.
//!
//! Cada chamada fica dentro de uma função segura. Os identificadores
//! (`HANDLE`) que precisam ser fechados vivem em um `OwnedHandle`, que os fecha
//! ao sair de escopo (RAII), inclusive nos caminhos de erro.

use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::PathBuf;
use std::process::Child;
use std::ptr;
use std::time::Duration;

use windows_sys::Win32::Foundation::{FILETIME, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::Security::TOKEN_QUERY;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetProcessTimes, INFINITE, OpenProcess, OpenProcessToken,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    QueryFullProcessImageNameW, WaitForSingleObject,
};
use windows_sys::Win32::System::WindowsProgramming::QueryUnbiasedInterruptTime;
use windows_sys::Win32::UI::Shell::GetUserProfileDirectoryW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MessageBoxW,
};

/// Maior caminho que o Windows aceita, em unidades UTF-16.
const MAX_WIDE_PATH: usize = 32_768;

/// Tempo que o PC passou **acordado** desde que o Windows iniciou. Suspensão e
/// hibernação não contam, ao contrário do `Instant`. É o mesmo relógio para
/// todos os processos.
pub fn awake_time() -> io::Result<Duration> {
    let mut value = 0u64;
    // SAFETY: a função só escreve um u64 no ponteiro recebido, que aponta para
    // uma variável local viva durante a chamada. Não há recurso a liberar.
    let ok = unsafe { QueryUnbiasedInterruptTime(&mut value) };
    check(ok)?;
    Ok(crate::ticks(value))
}

/// Horário de criação deste processo, na unidade do Windows.
pub fn own_start() -> io::Result<u64> {
    // SAFETY: devolve um pseudoidentificador constante, sempre válido, que não
    // é um recurso e não deve ser fechado.
    let current = unsafe { GetCurrentProcess() };
    creation_time(current)
}

/// Pasta do perfil do usuário, informada pelo Windows. Ignora as variáveis de
/// ambiente (D18).
pub fn user_profile() -> io::Result<PathBuf> {
    let mut raw: HANDLE = ptr::null_mut();
    // SAFETY: o pseudoidentificador do próprio processo é sempre válido, e
    // `raw` é uma variável local viva, onde o Windows escreve o identificador.
    let ok = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut raw) };
    check(ok)?;
    // SAFETY: a chamada acima teve sucesso, então `raw` é um identificador
    // aberto agora e sem outro dono. O `OwnedHandle` passa a ser o dono e o
    // fecha ao sair de escopo.
    let token = unsafe { OwnedHandle::from_raw_handle(raw) };

    let mut buffer = vec![0u16; MAX_WIDE_PATH];
    let mut size = buffer.len() as u32;
    // SAFETY: `token` está aberto durante a chamada; `buffer` tem exatamente
    // `size` posições, e o Windows não escreve além disso.
    let ok =
        unsafe { GetUserProfileDirectoryW(token.as_raw_handle(), buffer.as_mut_ptr(), &mut size) };
    check(ok)?;
    Ok(wide_to_path(&buffer))
}

/// Outro processo, aberto só para esperar o fim dele e consultar quem ele é.
///
/// Enquanto este valor existir, o Windows não reutiliza o PID.
#[derive(Debug)]
pub struct Process(OwnedHandle);

impl Process {
    pub fn open(pid: u32) -> io::Result<Self> {
        let access = PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION;
        // SAFETY: não recebe ponteiros. O 0 pede um identificador que processos
        // filhos não herdam.
        let raw = unsafe { OpenProcess(access, 0, pid) };
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `raw` não é nulo, acabou de ser aberto e não tem outro dono.
        // O `OwnedHandle` o fecha.
        Ok(Self(unsafe { OwnedHandle::from_raw_handle(raw) }))
    }

    /// Um segundo identificador para um processo filho. Permite esperar o fim
    /// dele em uma thread sem emprestar o `Child`, que outra usa para encerrar.
    pub fn of_child(child: &Child) -> io::Result<Self> {
        child.as_handle().try_clone_to_owned().map(Self)
    }

    pub fn started(&self) -> io::Result<u64> {
        creation_time(self.0.as_raw_handle())
    }

    /// Caminho completo do executável, informado pelo Windows.
    pub fn exe(&self) -> io::Result<PathBuf> {
        let mut buffer = vec![0u16; MAX_WIDE_PATH];
        let mut size = buffer.len() as u32;
        // SAFETY: o identificador está aberto enquanto `self` existir; `buffer`
        // tem exatamente `size` posições, e o Windows não escreve além disso.
        let ok = unsafe {
            QueryFullProcessImageNameW(
                self.0.as_raw_handle(),
                PROCESS_NAME_WIN32,
                buffer.as_mut_ptr(),
                &mut size,
            )
        };
        check(ok)?;
        Ok(wide_to_path(&buffer))
    }

    /// Espera o processo terminar. `None` espera para sempre. `Ok(false)`:
    /// o prazo venceu e ele continua vivo.
    pub fn wait(&self, timeout: Option<Duration>) -> io::Result<bool> {
        let millis = match timeout {
            // `INFINITE` é o maior u32; um prazo comum nunca pode virar ele.
            Some(limit) => u32::try_from(limit.as_nanos().div_ceil(1_000_000))
                .map_or(INFINITE - 1, |millis| millis.min(INFINITE - 1)),
            None => INFINITE,
        };
        // SAFETY: o identificador está aberto enquanto `self` existir, e `self`
        // está emprestado até a chamada voltar. Ele tem direito de espera.
        match unsafe { WaitForSingleObject(self.0.as_raw_handle(), millis) } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            _ => Err(io::Error::last_os_error()),
        }
    }
}

/// Mostra um aviso e só volta quando ele for respondido. Bloqueia a thread que
/// chama: com o app aberto, use uma thread própria, nunca a principal.
pub fn show_warning(text: &str) -> io::Result<()> {
    let text = to_wide(text);
    let title = to_wide("Dark Liquid Glass");
    // SAFETY: os dois textos são UTF-16 terminados em zero e continuam vivos
    // até a chamada voltar. A janela dona nula é permitida.
    let answer = unsafe {
        MessageBoxW(
            ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONWARNING | MB_SETFOREGROUND,
        )
    };
    check(answer)
}

fn creation_time(process: HANDLE) -> io::Result<u64> {
    let mut created = FILETIME::default();
    let mut unused = [FILETIME::default(); 3];
    let [exit, kernel, user] = &mut unused;
    // SAFETY: função privada, chamada só com um identificador aberto ou com o
    // pseudoidentificador deste processo. Os quatro ponteiros são de variáveis
    // locais vivas, distintas, onde o Windows escreve um FILETIME cada.
    let ok = unsafe { GetProcessTimes(process, &mut created, exit, kernel, user) };
    check(ok)?;
    Ok(u64::from(created.dwHighDateTime) << 32 | u64::from(created.dwLowDateTime))
}

/// As funções daqui devolvem zero em caso de falha.
fn check(result: i32) -> io::Result<()> {
    if result == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn to_wide(text: &str) -> Vec<u16> {
    std::ffi::OsStr::new(text)
        .encode_wide()
        .chain([0])
        .collect()
}

/// Lê até o zero final.
fn wide_to_path(buffer: &[u16]) -> PathBuf {
    let end = buffer.iter().position(|&unit| unit == 0);
    PathBuf::from(OsString::from_wide(&buffer[..end.unwrap_or(buffer.len())]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    #[test]
    fn awake_time_moves_forward() {
        let before = awake_time().unwrap();
        std::thread::sleep(Duration::from_millis(60));
        let passed = awake_time().unwrap() - before;
        assert!(passed >= Duration::from_millis(40), "{passed:?}");
        assert!(passed < Duration::from_secs(5), "{passed:?}");
    }

    #[test]
    fn own_process_is_identified() {
        let me = Process::open(std::process::id()).unwrap();
        assert_eq!(me.started().unwrap(), own_start().unwrap());
        assert_eq!(
            me.exe().unwrap().canonicalize().unwrap(),
            std::env::current_exe().unwrap().canonicalize().unwrap()
        );
        assert!(!me.wait(Some(Duration::ZERO)).unwrap());
    }

    #[test]
    fn end_of_another_process_is_noticed() {
        // `findstr` sem arquivo espera a entrada, que o teste controla.
        let mut child = Command::new("findstr")
            .arg("x")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let opened = Process::open(child.id()).unwrap();
        let of_child = Process::of_child(&child).unwrap();
        assert_ne!(opened.started().unwrap(), own_start().unwrap());
        assert_eq!(opened.started().unwrap(), of_child.started().unwrap());
        assert!(!opened.wait(Some(Duration::from_millis(100))).unwrap());
        drop(child.stdin.take());
        assert!(opened.wait(Some(Duration::from_secs(10))).unwrap());
        assert!(of_child.wait(None).unwrap());
        child.wait().unwrap();
    }

    #[test]
    fn pid_zero_cannot_be_opened() {
        assert!(Process::open(0).is_err());
    }

    #[test]
    fn profile_is_the_one_of_this_user() {
        let expected = std::env::var_os("USERPROFILE").unwrap();
        assert_eq!(user_profile().unwrap(), PathBuf::from(expected));
    }
}
