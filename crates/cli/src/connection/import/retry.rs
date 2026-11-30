#![doc = r" The command that accepts the changed rows an import kept as conflicts."]

use std::path::Path;

use clams_ledger::ConnectionId;
use serde_json::Value;

#[doc = r" Lists each conflict in the import `receipt` and the import command whose corrections"]
#[doc = r" accept them, or `None` when the import kept no conflict."]
pub(super) fn command(receipt: &Value, connection: ConnectionId, input: &Path) -> Option<String> {
    if let Some(files) = receipt.get("files").and_then(Value::as_array) {
        let mut combined = String::new();
        for entry in files {
            let Some(outcomes) = entry.get("outcomes") else {
                continue;
            };
            let Some(path) = entry.get("path").and_then(Value::as_str) else {
                continue;
            };
            let label = entry.get("file").and_then(Value::as_str);
            if let Some(section) = file_command(outcomes, connection, Path::new(path), label) {
                combined.push_str(&section);
            }
        }
        return (!combined.is_empty()).then_some(combined);
    }
    file_command(receipt.get("outcomes")?, connection, input, None)
}

fn file_command(
    outcomes: &Value,
    connection: ConnectionId,
    input: &Path,
    label: Option<&str>,
) -> Option<String> {
    let corrections = outcomes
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
    let heading = label.map_or_else(
        || "Changed since an earlier import of the same source rows, kept for review:".to_owned(),
        |name| {
            format!(
                "Changed since an earlier import of the same source rows, kept for review ({name}):"
            )
        },
    );
    Some(format!(
        "\n{heading}\n  {listed}\nTo replace them with this file's rows, run:\n  clams connection import {connection} {} --correction {flags}",
        shell_word(&input.to_string_lossy())
    ))
}

#[doc = r" `word` as one shell argument: bare when it holds only safe characters, else quoted for the host shell."]
#[cfg(unix)]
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

#[doc = r" `word` as one shell argument: bare when it holds only safe characters, else double-quoted on Windows."]
#[cfg(not(unix))]
fn shell_word(word: &str) -> String {
    let safe = !word.is_empty()
        && word.chars().all(|character| {
            character.is_ascii_alphanumeric() || "-_./\\:=@%+,".contains(character)
        });
    if safe {
        return word.to_owned();
    }
    format!("\"{}\"", word.replace('"', "\\\""))
}
