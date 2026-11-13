#![doc = "Resolves saved onchain sources by UUID or case-sensitive exact label."]

use clams_engine::EngineRead;
use clams_ledger::OnchainSourceId;
use clams_storage_sqlite::api::catalogue::OnchainSourceRecord;

use crate::storage::CliResult;

pub(crate) fn lookup(read: &EngineRead<'_>, selector: &str) -> CliResult<OnchainSourceRecord> {
    let by_label = read.onchain_source_by_label(selector)?;
    let by_id = if let Ok(id) = selector.parse::<OnchainSourceId>() {
        read.onchain_source(id)?
    } else {
        None
    };
    if let (Some(label), Some(id)) = (&by_label, &by_id)
        && label.definition.id != id.definition.id
    {
        return Err(format!(
            "onchain source selector {selector} is ambiguous: its label names source {} and its UUID names source {}; run onchain list and use another exact label or UUID",
            label.definition.id, id.definition.id
        ).into());
    }
    by_label.or(by_id).ok_or_else(|| {
        format!("onchain source {selector} was not found; run onchain list to find its UUID or case-sensitive exact label").into()
    })
}
