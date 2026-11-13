#![doc = r" One transaction's retained Bitcoin evidence records and the provenance each carries."]
mod provenance;
pub(crate) use provenance::provenance as archive_record_provenance;

use clams_bitcoin::archive::{ArchiveEvidence, ArchiveOutPoint, BitcoinArchiveRecord};

#[derive(Clone)]
pub(crate) struct SpendCandidate {
    pub outpoint: ArchiveOutPoint,
    pub txid: String,
    pub evidence: ArchiveEvidence,
}

pub(crate) struct EvidenceGroup {
    pub records: Vec<BitcoinArchiveRecord>,
    pub spend_candidates: Vec<SpendCandidate>,
}
