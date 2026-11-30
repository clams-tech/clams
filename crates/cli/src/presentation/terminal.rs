#![doc = r" Terminal width detection, Windows VT enablement and masked interactive secret prompts."]

#[cfg(unix)]
use std::io::BufRead as _;
#[cfg(any(unix, windows))]
use std::io::{IsTerminal as _, Write as _};
#[cfg(unix)]
use std::sync::Mutex;

#[cfg(unix)]
static SAVED_TERMIOS: Mutex<Option<rustix::termios::Termios>> = Mutex::new(None);

#[doc = r" The column count of the terminal on stdout, or `None` when stdout is not a terminal."]
#[cfg(unix)]
pub(super) fn stdout_columns() -> Option<usize> {
    let Ok(size) = rustix::termios::tcgetwinsize(std::io::stdout()) else {
        return None;
    };
    match usize::from(size.ws_col) {
        0 => None,
        columns => Some(columns),
    }
}

#[doc = r" The visible column count of the Windows console on stdout, or `None` when stdout is not a console."]
#[cfg(windows)]
pub(super) fn stdout_columns() -> Option<usize> {
    let Ok(info) = winapi_util::console::screen_buffer_info(std::io::stdout()) else {
        return None;
    };
    let rect = info.window_rect();
    let span = rect.right.checked_sub(rect.left)?.checked_add(1)?;
    let Ok(columns) = usize::try_from(span) else {
        return None;
    };
    (columns > 0).then_some(columns)
}

#[doc = r" The column count of the terminal on stdout; unknown off Unix and Windows, where only `COLUMNS` sets it."]
#[cfg(not(any(unix, windows)))]
pub(super) const fn stdout_columns() -> Option<usize> {
    None
}

#[doc = r" Enables virtual terminal ANSI color processing on Windows consoles when supported."]
#[cfg(windows)]
pub(super) fn enable_ansi_colors() -> bool {
    anstyle_query::windows::enable_ansi_colors().unwrap_or(false)
}

#[doc = r" Terminal ANSI color escapes work natively on Unix and non-Windows targets."]
#[cfg(not(windows))]
pub(super) const fn enable_ansi_colors() -> bool {
    true
}

#[doc = r" Restores saved terminal attributes before an interrupt exits the process."]
#[cfg(unix)]
pub(crate) fn restore_terminal() {
    if let Ok(mut slot) = SAVED_TERMIOS.lock()
        && let Some(original) = slot.take()
    {
        let stdin = std::io::stdin();
        if rustix::termios::tcsetattr(&stdin, rustix::termios::OptionalActions::Now, &original)
            .is_err()
        {}
    }
}

#[doc = r" Restores saved terminal attributes before an interrupt exits the process."]
#[cfg(not(unix))]
pub(crate) const fn restore_terminal() {}

#[cfg(unix)]
struct EchoGuard;

#[cfg(unix)]
impl Drop for EchoGuard {
    fn drop(&mut self) {
        restore_terminal();
    }
}

#[doc = r" Reads a single secret line from an interactive TTY with terminal echo disabled,"]
#[doc = r" writing `prompt` to stderr and restoring terminal echo even if reading fails."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Fails if stdin is not an interactive terminal, terminal attributes cannot be changed,"]
#[doc = r" or reading the line fails or exceeds `max_bytes`."]
#[cfg(unix)]
pub(crate) fn prompt_secret_tty(
    prompt: &str,
    max_bytes: usize,
) -> crate::storage::CliResult<Vec<u8>> {
    let stdin = std::io::stdin();
    if !stdin.is_terminal() {
        return Err("standard input is not an interactive terminal".into());
    }
    let original = rustix::termios::tcgetattr(&stdin)?;
    let mut masked = original.clone();
    masked.local_modes.remove(rustix::termios::LocalModes::ECHO);
    if let Ok(mut slot) = SAVED_TERMIOS.lock() {
        *slot = Some(original);
    }
    let _guard = EchoGuard;
    rustix::termios::tcsetattr(&stdin, rustix::termios::OptionalActions::Now, &masked)?;
    let mut stderr = std::io::stderr().lock();
    stderr.write_all(prompt.as_bytes())?;
    stderr.flush()?;
    let mut line = String::new();
    let read = stdin.lock().read_line(&mut line)?;
    stderr.write_all(b"\n")?;
    stderr.flush()?;
    if read == 0 {
        return Err("end of input before a key was entered".into());
    }
    if line.len() > max_bytes {
        return Err(format!("entered secret exceeds the {max_bytes}-byte input limit").into());
    }
    Ok(line.into_bytes())
}

#[doc = r" Reads a single secret line from an interactive Windows console with echo disabled,"]
#[doc = r" writing `prompt` to stderr and restoring console mode even if reading fails."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Fails if stdin is not an interactive terminal, reading the line fails,"]
#[doc = r" or the entered secret is empty or exceeds `max_bytes`."]
#[cfg(windows)]
pub(crate) fn prompt_secret_tty(
    prompt: &str,
    max_bytes: usize,
) -> crate::storage::CliResult<Vec<u8>> {
    if !std::io::stdin().is_terminal() {
        return Err("standard input is not an interactive terminal".into());
    }
    let mut stderr = std::io::stderr().lock();
    stderr.write_all(prompt.as_bytes())?;
    stderr.flush()?;
    drop(stderr);
    let line = rpassword::read_password()?;
    let mut stderr = std::io::stderr().lock();
    stderr.write_all(b"\n")?;
    stderr.flush()?;
    if line.is_empty() {
        return Err("end of input before a key was entered".into());
    }
    if line.len() > max_bytes {
        return Err(format!("entered secret exceeds the {max_bytes}-byte input limit").into());
    }
    Ok(line.into_bytes())
}

#[doc = r" Off Unix and Windows, masked terminal prompts are unavailable; callers should pass `--key-file` or `--key-stdin`."]
#[cfg(not(any(unix, windows)))]
pub(crate) fn prompt_secret_tty(
    _prompt: &str,
    _max_bytes: usize,
) -> crate::storage::CliResult<Vec<u8>> {
    Err("masked terminal prompts are unavailable on this platform; pass --key-file FILE or --key-stdin".into())
}
