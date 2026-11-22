#![doc = r" The width of the terminal that stdout writes to, when stdout is one."]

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
