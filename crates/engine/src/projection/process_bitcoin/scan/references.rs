#![doc = r" The evidence a funding or closing application links its group to."]

use super::Scan;
use crate::ProjectionError;
use bitcoin::Txid;
use clams_bitcoin::archive::{ArchiveEvidence, BitcoinArchiveRecord, ClosingApplicationInput};

#[doc = r" The evidence identities `record` references, which the group of its transaction must hold."]
#[doc = r" Only funding and closing applications reference evidence."]
pub(super) fn evidence_references(record: &BitcoinArchiveRecord) -> Vec<&ArchiveEvidence> {
    match record {
        BitcoinArchiveRecord::ClosingApplication(input) => closing_references(input),
        BitcoinArchiveRecord::FundingApplication(input) => input
            .active_spend
            .iter()
            .map(|selection| &selection.chain_evidence)
            .chain(
                input
                    .claims
                    .iter()
                    .map(|claim| &claim.commitment_application),
            )
            .collect(),
        BitcoinArchiveRecord::Scope(_)
        | BitcoinArchiveRecord::NativeTransaction(_)
        | BitcoinArchiveRecord::Transaction(_)
        | BitcoinArchiveRecord::PreviousTransaction(_)
        | BitcoinArchiveRecord::SpentOutputs(_)
        | BitcoinArchiveRecord::Ownership(_)
        | BitcoinArchiveRecord::Purpose(_)
        | BitcoinArchiveRecord::Confirmation(_)
        | BitcoinArchiveRecord::Channel(_)
        | BitcoinArchiveRecord::ChannelCoverage(_)
        | BitcoinArchiveRecord::SpendSet(_)
        | BitcoinArchiveRecord::Support(_)
        | BitcoinArchiveRecord::ChainMovement(_) => Vec::new(),
    }
}

fn closing_references(input: &ClosingApplicationInput) -> Vec<&ArchiveEvidence> {
    let mut references: Vec<&ArchiveEvidence> = input
        .active_spend
        .iter()
        .map(|selection| &selection.chain_evidence)
        .collect();
    references.push(&input.observed_transaction);
    references.push(&input.funding_transaction);
    references.extend(input.protocol.evidence.iter());
    references.extend(input.parties.iter().map(|party| &party.evidence));
    references
}

impl Scan<'_> {
    #[doc = r" The archived transaction `evidence` identifies, when it is exactly the identity of a transaction record"]
    #[doc = r" some source's archive wrote. Policy records are found by identity in the policy index instead. Evidence"]
    #[doc = r" that names no record at all reaches the reference validation of the archive group, which rejects it."]
    pub(super) fn archived_txid(
        &self,
        evidence: &ArchiveEvidence,
    ) -> Result<Option<Txid>, ProjectionError> {
        let Some(text) = self
            .sources
            .iter()
            .find_map(|source| source.rows.row_txid(evidence))
        else {
            return Ok(None);
        };
        text.parse()
            .map(Some)
            .map_err(ProjectionError::invalid_because(
                "lifecycle evidence names an archive record with a non-canonical transaction id",
            ))
    }
}
