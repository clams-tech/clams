#![doc = r" Stable unit issues of on-chain review outcomes."]

use crate::projection::unit_issue::unit_issue as stored;
use clams_journal::artifact::UnitIssue;
use clams_storage_sqlite::{
    ISSUE_CODE_BITCOIN_FAILED, ISSUE_CODE_BITCOIN_NEEDS_REVIEW, UNIT_KIND_BITCOIN_TX,
};

#[doc = r" The issue a review or failed outcome of `unit` raises on `network`."]
#[doc = r""]
#[doc = r" `unit` is the displayed transaction identifier, or the name of a retained input that"]
#[doc = r" failed before it named a transaction. The key names no connection, so it survives a"]
#[doc = r" change of who owns the transaction; the caller attributes the issue afterwards. `ordinal` tells apart"]
#[doc = r" the several issues of one code in one transaction: 0 for the outcome's own, then one per related issue."]
pub(in crate::projection) fn unit_issue(
    network: &str,
    unit: &str,
    failed: bool,
    ordinal: u32,
    detail: Vec<u8>,
) -> Result<UnitIssue, crate::ProjectionError> {
    let code = if failed {
        ISSUE_CODE_BITCOIN_FAILED
    } else {
        ISSUE_CODE_BITCOIN_NEEDS_REVIEW
    };
    let mut issue = stored(
        code,
        UNIT_KIND_BITCOIN_TX,
        format!("{network}:{unit}").into_bytes(),
        None,
        ordinal,
        detail,
    );
    if let Ok(txid) = unit.parse::<bitcoin::Txid>() {
        let network = network
            .parse()
            .map_err(crate::ProjectionError::invalid_because(
                "invalid Bitcoin issue network",
            ))?;
        issue.event_id = Some(
            super::origin(network, &txid.to_string())?
                .canonical_entity_id()
                .to_owned(),
        );
    }
    Ok(issue)
}
