#![doc = "Compact Bitcoin statement input evidence for native transaction accounting."]

use bitcoin::Txid;
use clams_bitcoin::archive::{
    ArchiveEvidence, ArchiveSpentOutput, BitcoinArchiveRecord, SpentOutputsInput,
};
use clams_source::{OriginalPayload, RecordEncoding};

#[doc = "The compact archive evidence record for the inputs this transaction spends."]
pub(crate) fn spent_record(
    scope: &super::ChainArchiveScope,
    archive_id: &str,
    txid: Txid,
    outputs: Vec<ArchiveSpentOutput>,
) -> Result<BitcoinArchiveRecord, serde_json::Error> {
    let payload = serde_json::to_vec(&outputs)?;
    Ok(BitcoinArchiveRecord::SpentOutputs(SpentOutputsInput {
        txid: txid.to_string(),
        evidence: ArchiveEvidence {
            source: scope.provider.clone(),
            record: format!("chain-archive:{archive_id}:statement-prevouts:{txid}"),
        },
        outputs,
        payload: OriginalPayload::new(payload, RecordEncoding::Json),
    }))
}
