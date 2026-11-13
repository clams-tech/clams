#![doc = "Ownership authority: which watched scripts the connection's owner asserts to own."]

use clams_bitcoin::archive::{
    ArchiveEvidence, ArchiveOwnershipTarget, BitcoinArchiveRecord, OwnershipInput,
};
use clams_source::{OriginalPayload, RecordEncoding};
use clams_storage_sqlite::WatchedScript;

use super::{
    records::ChainArchiveError,
    scope::{ChainArchiveScope, OwnershipRule},
};

#[derive(serde::Serialize)]
struct OwnershipAuthority<'a> {
    assertion: &'static str,
    connection_id: String,
    owned_connection: String,
    archive_id: &'a str,
    member: u32,
    index: u32,
}

#[doc = "Whether the connection's owner asserts that `script` is owned."]
pub(crate) fn asserted(rule: OwnershipRule, script: &WatchedScript) -> bool {
    match rule {
        OwnershipRule::ScriptsWithHistory => script.status.is_some(),
        OwnershipRule::EveryScript => true,
    }
}

#[doc = "The positive script-ownership record for one watched script."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Fails when the ownership receipt cannot be encoded."]
pub(crate) fn ownership_record(
    scope: &ChainArchiveScope,
    archive_id: &str,
    member: u32,
    index: u32,
    script: &[u8],
) -> Result<BitcoinArchiveRecord, ChainArchiveError> {
    let payload = serde_json::to_vec(&OwnershipAuthority {
        assertion: "caller-owned-derived-script-v1",
        connection_id: scope.connection_id.to_string(),
        owned_connection: scope.owned_connection.to_string(),
        archive_id,
        member,
        index,
    })?;
    Ok(BitcoinArchiveRecord::Ownership(OwnershipInput {
        evidence: ArchiveEvidence {
            source: scope.wallet_feed.clone(),
            record: format!("chain-archive:{archive_id}:ownership:{member}:{index}"),
        },
        target: ArchiveOwnershipTarget::Script(script.to_vec()),
        owned: true,
        payload: OriginalPayload::new(payload, RecordEncoding::Json),
    }))
}

#[doc = "Positive script-ownership records for the scripts of one page of watched scripts."]
pub(super) fn ownership_records(
    scope: &ChainArchiveScope,
    archive_id: &str,
    page: &[WatchedScript],
) -> Result<Vec<BitcoinArchiveRecord>, ChainArchiveError> {
    page.iter()
        .filter(|script| asserted(scope.ownership, script))
        .map(|script| {
            ownership_record(
                scope,
                archive_id,
                script.member,
                script.index,
                &script.script,
            )
        })
        .collect()
}
