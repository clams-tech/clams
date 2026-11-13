#![doc = "Turns a connection's Bitcoin wallet policy into the ownership, purpose, spend set, coverage, funding, support and closing records it adds to the archive stream, each tagged with a policy evidence reference."]

use clams_bitcoin::archive::{
    ArchiveEvidence, BitcoinArchiveRecord, CoverageInput, OwnershipInput, PurposeInput,
    SpendSetInput,
};
use clams_bitcoin::policy::BitcoinWalletPolicy;
use clams_ledger::ConnectionId;
use clams_source::{OriginalPayload, RecordEncoding};

use super::{policy_source, policy_wallet_source};

#[derive(serde::Serialize)]
struct Receipt<'a> {
    policy: &'static str,
    connection: String,
    kind: &'a str,
    ordinal: usize,
}

struct Stamp {
    connection: ConnectionId,
    source: String,
    wallet_source: String,
}

impl Stamp {
    fn evidence(&self, kind: &str, ordinal: usize) -> ArchiveEvidence {
        ArchiveEvidence {
            source: self.source.clone(),
            record: format!("policy:{kind}:{ordinal}"),
        }
    }

    fn wallet_evidence(&self, kind: &str, ordinal: usize) -> ArchiveEvidence {
        ArchiveEvidence {
            source: self.wallet_source.clone(),
            record: format!("policy:{kind}:{ordinal}"),
        }
    }

    fn payload(&self, kind: &str, ordinal: usize) -> Result<OriginalPayload, serde_json::Error> {
        let bytes = serde_json::to_vec(&Receipt {
            policy: "clams.connection-policy.v1",
            connection: self.connection.to_string(),
            kind,
            ordinal,
        })?;
        Ok(OriginalPayload::new(bytes, RecordEncoding::Json))
    }
}

#[doc = "The archive records `policy` adds to the connection's archive stream, in index order."]
#[doc = ""]
#[doc = "`archive_has_channel_coverage` is true when the archive stream already asserts channel"]
#[doc = "coverage, in which case the policy's own assertion is not repeated."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Fails when a receipt payload cannot be encoded."]
pub(crate) fn policy_records(
    connection: ConnectionId,
    policy: &BitcoinWalletPolicy,
    archive_has_channel_coverage: bool,
) -> Result<Vec<BitcoinArchiveRecord>, serde_json::Error> {
    let stamp = Stamp {
        connection,
        source: policy_source(connection),
        wallet_source: policy_wallet_source(connection),
    };
    let mut records = Vec::new();
    for (ordinal, assertion) in policy.ownership.iter().enumerate() {
        records.push(BitcoinArchiveRecord::Ownership(OwnershipInput {
            evidence: stamp.wallet_evidence("ownership", ordinal),
            target: assertion.target.clone(),
            owned: assertion.owned,
            payload: stamp.payload("ownership", ordinal)?,
        }));
    }
    for (ordinal, assertion) in policy.purposes.iter().enumerate() {
        records.push(BitcoinArchiveRecord::Purpose(PurposeInput {
            txid: assertion.txid.clone(),
            target: assertion.target.clone(),
            purpose: assertion.purpose,
            evidence: stamp.evidence("purpose", ordinal),
            payload: stamp.payload("purpose", ordinal)?,
        }));
    }
    for (ordinal, assertion) in policy.spend_sets.iter().enumerate() {
        records.push(BitcoinArchiveRecord::SpendSet(SpendSetInput {
            outpoint: assertion.outpoint.clone(),
            complete: assertion.complete,
            candidates: assertion.candidates.clone(),
            evidence: stamp.evidence("spend-set", ordinal),
            payload: stamp.payload("spend-set", ordinal)?,
        }));
    }
    if policy.channel_coverage_complete && !archive_has_channel_coverage {
        records.push(BitcoinArchiveRecord::ChannelCoverage(CoverageInput {
            complete: true,
            evidence: stamp.evidence("channel-coverage", 0),
            payload: stamp.payload("channel-coverage", 0)?,
        }));
    }
    if let Some(funding) = &policy.funding {
        records.push(BitcoinArchiveRecord::FundingApplication(funding.clone()));
    }
    if let Some(closing) = &policy.closing {
        records.extend(
            closing
                .support
                .iter()
                .cloned()
                .map(BitcoinArchiveRecord::Support),
        );
        records.push(BitcoinArchiveRecord::ClosingApplication(Box::new(
            closing.application.clone(),
        )));
    }
    Ok(records)
}
