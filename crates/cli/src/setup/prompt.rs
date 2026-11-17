#![doc = "Collects missing setup answers only from an interactive terminal."]

use std::io::{self, BufRead as _, IsTerminal as _, Read as _, Write as _};

use clams_storage_sqlite::api::MAX_DURABLE_IDENTITY_BYTES;

use crate::storage::CliResult;

pub(super) fn enabled(no_input: bool, json_output: bool) -> bool {
    !no_input && !json_output && io::stdin().is_terminal()
}

#[doc = "Returns the explicit answer, else asks for it as [`required`] does."]
pub(super) fn given_or_required(
    given: Option<&str>,
    label: &str,
    needed: &str,
    interactive: bool,
) -> CliResult<String> {
    match given {
        Some(value) => Ok(value.to_owned()),
        None => required(label, needed, interactive),
    }
}

pub(super) fn required(label: &str, needed: &str, interactive: bool) -> CliResult<String> {
    if !interactive {
        return Err(format!("setup needs {needed}; pass it explicitly or run setup in a terminal without --json or --no-input; see setup --help").into());
    }
    let mut stderr = io::stderr().lock();
    write!(stderr, "{label}: ")?;
    stderr.flush()?;
    drop(stderr);
    let maximum = u64::try_from(MAX_DURABLE_IDENTITY_BYTES)?
        .checked_add(1)
        .ok_or("setup answer size overflows")?;
    let mut answer = String::new();
    let count = io::stdin().lock().take(maximum).read_line(&mut answer)?;
    if count == 0 {
        return Err("setup cancelled at end of input; no configuration was saved".into());
    }
    if count > MAX_DURABLE_IDENTITY_BYTES {
        return Err("setup answer is too long; no configuration was saved".into());
    }
    let value = answer.trim();
    if value.is_empty() {
        return Err(format!("setup needs {needed}; no configuration was saved").into());
    }
    Ok(value.to_owned())
}
