#![doc = "The one confirmation every removal command, and plugin install, obtains before it writes."]

use std::io::{self, BufRead as _, IsTerminal as _, Read as _, Write as _};

use crate::{args::removal::RemovalArgs, storage::CliResult};

const ANSWER: &str = "yes";

#[doc = "Confirms `action`, a gerund phrase such as `deleting tag x`, unless `--dry-run` or `--yes` was given."]
#[doc = ""]
#[doc = "An interactive terminal is asked on stderr and only the answer `yes` continues. Without a"]
#[doc = "terminal on stdin, or with `--json`, confirmation is unavailable."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Returns a rejection naming `--yes` when confirmation is unavailable, and a cancellation when"]
#[doc = "the answer is not `yes` or input ends. Either way nothing has been written."]
pub(crate) fn confirm_removal(removal: RemovalArgs, action: &str) -> CliResult<()> {
    if removal.dry_run || removal.yes {
        return Ok(());
    }
    if super::json_mode() || !io::stdin().is_terminal() {
        return Err(format!(
            "{action} requires --yes outside an interactive terminal or with --json; nothing was changed"
        )
        .into());
    }
    let mut stderr = io::stderr().lock();
    write!(stderr, "Confirm {action}? Type yes to continue: ")?;
    stderr.flush()?;
    drop(stderr);
    let limit = u64::try_from(ANSWER.len())?
        .checked_add(2)
        .ok_or("confirmation answer size overflows")?;
    let mut answer = String::new();
    let count = io::stdin().lock().take(limit).read_line(&mut answer)?;
    if count == 0 {
        return Err(format!("{action} cancelled at end of input; nothing was changed").into());
    }
    if answer.trim_end_matches(['\r', '\n']) != ANSWER {
        return Err(format!("{action} was not confirmed; nothing was changed").into());
    }
    Ok(())
}

#[doc = "Prompts an interactive terminal to confirm `action`, returning `Ok(true)` for `yes` and `Ok(false)` when declined or at end of input."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Returns an error only when terminal output or input fails."]
pub(crate) fn prompt_yes(action: &str) -> CliResult<bool> {
    let mut stderr = io::stderr().lock();
    write!(stderr, "Confirm {action}? Type yes to continue: ")?;
    stderr.flush()?;
    drop(stderr);
    let limit = u64::try_from(ANSWER.len())?
        .checked_add(2)
        .ok_or("confirmation answer size overflows")?;
    let mut answer = String::new();
    let count = io::stdin().lock().take(limit).read_line(&mut answer)?;
    Ok(count > 0 && answer.trim_end_matches(['\r', '\n']) == ANSWER)
}
