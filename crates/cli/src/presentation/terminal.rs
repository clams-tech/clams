#![doc = r" Terminal width detection and masked interactive secret prompts."]

use std::io::{BufRead as _, IsTerminal as _, Write as _};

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

#[doc = r" The column count of the terminal on stdout; unknown off Unix, where only `COLUMNS` sets it."]
#[cfg(not(unix))]
pub(super) const fn stdout_columns() -> Option<usize> {
    None
}

#[cfg(unix)]
struct EchoGuard {
    original: rustix::termios::Termios,
}

#[cfg(unix)]
impl Drop for EchoGuard {
    fn drop(&mut self) {
        let stdin = std::io::stdin();
        if rustix::termios::tcsetattr(
            &stdin,
            rustix::termios::OptionalActions::Now,
            &self.original,
        )
        .is_err()
        {}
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
    rustix::termios::tcsetattr(&stdin, rustix::termios::OptionalActions::Now, &masked)?;
    let _guard = EchoGuard { original };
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

#[doc = r" Off Unix, masked terminal prompts are unavailable; callers should pass `--key-file` or `--key-stdin`."]
#[cfg(not(unix))]
pub(crate) fn prompt_secret_tty(
    _prompt: &str,
    _max_bytes: usize,
) -> crate::storage::CliResult<Vec<u8>> {
    Err("masked terminal prompts are unavailable on this platform; pass --key-file FILE or --key-stdin".into())
}
