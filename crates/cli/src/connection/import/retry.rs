#![doc = r" The command that accepts the changed rows an import kept as conflicts."]

use std::path::Path;

use clams_ledger::ConnectionId;
use serde_json::Value;

#[doc = r" Lists each conflict in the import `receipt` and the import command whose corrections"]
#[doc = r" accept them, or `None` when the import kept no conflict."]
pub(super) fn command(receipt: &Value, connection: ConnectionId, input: &Path) -> Option<String> {
    let corrections = receipt
        .get("outcomes")?
        .as_array()?
        .iter()
        .filter(|outcome| outcome.get("outcome_event_id") != outcome.get("requested_event_id"))
        .filter_map(|outcome| {
            let event = outcome.get("requested_event_id")?.as_str()?;
            let revision = outcome.get("current_target_revision")?;
            Some(format!("{event}={revision}"))
        })
        .collect::<Vec<_>>();
    if corrections.is_empty() {
        return None;
    }
    let listed = corrections.join("\n  ");
    let flags = corrections
        .iter()
        .map(|correction| shell_word(correction))
        .collect::<Vec<_>>()
        .join(" --correction ");
    Some(format!(
        "\nChanged since an earlier import of the same source rows, kept for review:\n  {listed}\nTo replace them with this file's rows, run:\n  clams-cli connection import --connection {connection} --input {} --correction {flags}",
        shell_word(&input.to_string_lossy())
    ))
}

#[doc = r" `word` as one POSIX shell word: bare when it holds only safe characters, else single-quoted."]
fn shell_word(word: &str) -> String {
    let safe = !word.is_empty()
        && word
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "-_./:=@%+,".contains(character));
    if safe {
        return word.to_owned();
    }
    format!("'{}'", word.replace('\'', "'\\''"))
}
