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
    crate::selector::exact(
        selector,
        &crate::selector::Terms {
            kind: "onchain source",
            short_kind: "source",
            name: "label",
            list: "onchain",
            exact_name: "case-sensitive exact label",
        },
        by_label,
        by_id,
        |record| record.definition.id,
    )
}
