#![doc = r" Explicit active-chain selection retained beside funding and closing applications."]

use super::{ArchiveEvidence, ClosingApplicationError as Error, closing::validation::check_text};
use clams_source::{OriginalPayload, Timestamp};
use serde::{Deserialize, Serialize};

#[doc = r" Explicit chain selection without deleting competing transaction observations."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActiveChainSpendInput {
    #[doc = r" Original selection identity, also naming the selected spend snapshot."]
    pub evidence: ArchiveEvidence,
    #[doc = r" Original selection assertion contents."]
    pub payload: OriginalPayload,
    #[doc = r" Exact transaction selected from the retained candidates."]
    pub txid: String,
    #[doc = r" Inclusion block claimed by this selection, crosschecked with sibling evidence."]
    pub block_hash: String,
    #[doc = r" Inclusion height, independently crosschecked with retained confirmation."]
    pub height: u32,
    #[doc = r" Inclusion block time, independently crosschecked with retained confirmation."]
    pub timestamp: Timestamp,
    #[doc = r" Active chain tip used by the original assertion."]
    pub tip_hash: String,
    #[doc = r" Height of the asserted tip."]
    pub tip_height: u32,
    #[doc = r" Original complete tip and ancestry evidence; the engine never infers it."]
    pub chain_evidence: ArchiveEvidence,
}

fn evidence(reference: &ArchiveEvidence) -> Result<(), Error> {
    check_text(&reference.source, "evidence source")?;
    check_text(&reference.record, "evidence record")
}

pub(crate) fn active_spend(selection: &ActiveChainSpendInput, txid: &str) -> Result<(), Error> {
    evidence(&selection.evidence)?;
    evidence(&selection.chain_evidence)?;
    let selected = selection
        .txid
        .parse::<bitcoin::Txid>()
        .map_err(Error::hash("selected transaction"))?;
    let expected = txid
        .parse::<bitcoin::Txid>()
        .map_err(Error::hash("commitment transaction"))?;
    let block = selection
        .block_hash
        .parse::<bitcoin::BlockHash>()
        .map_err(Error::hash("confirmation block"))?;
    let tip = selection
        .tip_hash
        .parse::<bitcoin::BlockHash>()
        .map_err(Error::hash("active tip"))?;
    if selected != expected
        || selection.tip_height < selection.height
        || (selection.tip_height == selection.height && tip != block)
    {
        return Err(Error::Conflict("active-chain selection"));
    }
    Ok(())
}
