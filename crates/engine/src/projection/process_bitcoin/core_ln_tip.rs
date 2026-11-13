#![doc = r" Core Lightning tip capture for node-reported inclusion."]

use clams_bitcoin::archive::BitcoinArchiveScope;
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::ConnectionKind;

use crate::{Engine, ProjectionError};

#[doc = r" The node-reported tip, bound to the run whose native records the archive holds."]
pub(super) fn capture(
    engine: &Engine,
    connection_id: ConnectionId,
    kind: ConnectionKind,
    archive_scope: &BitcoinArchiveScope,
) -> Result<Option<u32>, ProjectionError> {
    if kind != ConnectionKind::CoreLn
        || archive_scope.snapshot.source
            != crate::connections::core_ln::native_wallet_source(connection_id)
    {
        return Ok(None);
    }
    let tip = crate::connections::core_ln::archive::reported_tip(engine, connection_id)?;
    Ok(tip
        .height
        .filter(|_| tip.label == archive_scope.snapshot.record))
}
