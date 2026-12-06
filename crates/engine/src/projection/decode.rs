#![doc = "Decodes archived records offline and checks they belong to the plan and its network."]

use super::{
    ArchivedJournalIssue, ArchivedJournalIssueKind, ArchivedLightningOptions,
    ArchivedLightningProjection, DecodedFact, DecodedRecord, EntityStatus, OfflineDecodeError,
    canonical_entity_id, collect_lightning_outcomes, observation_label, project_forward,
    project_invoice, project_payment,
};
use crate::connections::archived_record::ArchivedRecord;

#[doc = r" Whether the record belongs to the plan: a known wallet's owned record on the plan's network."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`OfflineDecodeError::NetworkMismatch`] when the record's network is not the plan's."]
pub(super) fn observation_included(
    record: &ArchivedRecord,
    options: &ArchivedLightningOptions,
) -> Result<bool, OfflineDecodeError> {
    if !options.rules.is_known_wallet(record.connection_id)
        || record.attribution() != clams_source::AttributionRole::Owned
    {
        return Ok(false);
    }
    let network = match record.network {
        clams_source::BitcoinNetwork::Bitcoin => clams_journal::lightning::Network::Bitcoin,
        clams_source::BitcoinNetwork::Testnet => clams_journal::lightning::Network::Testnet,
        clams_source::BitcoinNetwork::Signet => clams_journal::lightning::Network::Signet,
        clams_source::BitcoinNetwork::Regtest => clams_journal::lightning::Network::Regtest,
        clams_source::BitcoinNetwork::Testnet4 => clams_journal::lightning::Network::Testnet4,
    };
    if network != options.network {
        return Err(OfflineDecodeError::NetworkMismatch);
    }
    Ok(true)
}

pub(super) fn project_decoded_lightning_with_origin(
    record: &ArchivedRecord,
    decoded: DecodedRecord,
    origin: &clams_journal::JournalOrigin,
    options: &ArchivedLightningOptions,
) -> ArchivedLightningProjection {
    if ordinary_nonsettled(record, &decoded.fact) {
        return ArchivedLightningProjection {
            journals: Vec::new(),
            issues: Vec::new(),
        };
    }
    let observation_id = observation_label(record);
    let source_authority =
        match super::archived_issue::source_authority_or_failure(record, &observation_id) {
            Ok(authority) => authority,
            Err(failed) => return failed,
        };
    let (outcomes, details) = match decoded.fact {
        DecodedFact::PaymentPart(fact) => {
            return super::observed_payment_part::project(record, &fact, origin, options);
        }
        DecodedFact::Payment(fact) if fact.status == EntityStatus::Complete => {
            let details = clams_journal::JournalSourceDetails {
                memo: fact.description.clone(),
                label: fact.label.clone(),
                payment_hash: Some(bitcoin::hex::DisplayHex::to_lower_hex_string(
                    &fact.payment_hash,
                )),
                counterparty_address: None,
            };
            (project_payment(record, &fact, options), details)
        }
        DecodedFact::Invoice(fact) if fact.status == EntityStatus::Complete => {
            let details = clams_journal::JournalSourceDetails {
                memo: fact.description.clone(),
                label: fact.label.clone(),
                payment_hash: Some(bitcoin::hex::DisplayHex::to_lower_hex_string(
                    &fact.payment_hash,
                )),
                counterparty_address: None,
            };
            (project_invoice(record, &fact, options), details)
        }
        DecodedFact::Forward(fact) if fact.status == EntityStatus::Complete => (
            project_forward(record, &fact, options),
            clams_journal::JournalSourceDetails::default(),
        ),
        DecodedFact::Payment(_) | DecodedFact::Invoice(_) | DecodedFact::Forward(_) => {
            return ArchivedLightningProjection {
                journals: Vec::new(),
                issues: vec![ArchivedJournalIssue {
                    event_id: Some(origin.canonical_entity_id().to_owned()),
                    observation_id,
                    kind: ArchivedJournalIssueKind::NeedsReview,
                    detail: "source fact is not complete".to_owned(),
                    source_authority,
                }],
            };
        }
        DecodedFact::Channel(_) | DecodedFact::Transaction(_) | DecodedFact::NativeMovement(_) => {
            return ArchivedLightningProjection {
                journals: Vec::new(),
                issues: vec![ArchivedJournalIssue {
                    event_id: Some(origin.canonical_entity_id().to_owned()),
                    observation_id,
                    kind: ArchivedJournalIssueKind::NeedsReview,
                    detail: "fact requires explicit ownership and reconciliation evidence"
                        .to_owned(),
                    source_authority,
                }],
            };
        }
    };
    match outcomes {
        Ok(outcomes) => {
            let mut projection = collect_lightning_outcomes(
                &observation_id,
                origin,
                outcomes,
                source_authority.as_ref(),
            );
            if !details.is_empty() {
                projection.journals = projection
                    .journals
                    .into_iter()
                    .map(|env| env.with_details(details.clone()))
                    .collect();
            }
            projection
        }
        Err(detail) => ArchivedLightningProjection {
            journals: Vec::new(),
            issues: vec![ArchivedJournalIssue {
                event_id: Some(origin.canonical_entity_id().to_owned()),
                observation_id,
                kind: ArchivedJournalIssueKind::Failed,
                detail,
                source_authority,
            }],
        },
    }
}

fn ordinary_nonsettled(record: &ArchivedRecord, fact: &DecodedFact) -> bool {
    let supported = match fact {
        DecodedFact::Invoice(_) => {
            record.source_version == clams_source::cln_rest::source_version()
                || record.source_version == clams_source::lnd_rest::source_version()
                || record.source_version == clams_source::lnd_grpc::source_version()
        }
        DecodedFact::Payment(_) => {
            record.source_version == clams_source::lnd_rest::source_version()
                || record.source_version == clams_source::lnd_grpc::source_version()
        }
        DecodedFact::Forward(_)
        | DecodedFact::PaymentPart(_)
        | DecodedFact::Channel(_)
        | DecodedFact::Transaction(_)
        | DecodedFact::NativeMovement(_) => false,
    };
    let status = match fact {
        DecodedFact::Invoice(fact) => fact.status,
        DecodedFact::Payment(fact) => fact.status,
        DecodedFact::Forward(fact) => fact.status,
        DecodedFact::PaymentPart(_)
        | DecodedFact::Channel(_)
        | DecodedFact::Transaction(_)
        | DecodedFact::NativeMovement(_) => return false,
    };

    (supported || record.source_version.protocol == clams_source::SourceProtocol::LightningCsv)
        && matches!(status, EntityStatus::Pending | EntityStatus::Failed)
}

pub(super) fn canonical_journal_origin(
    record: &ArchivedRecord,
    decoded: &DecodedRecord,
    decoder_version: u32,
) -> Result<clams_journal::JournalOrigin, String> {
    let context = record.context(decoder_version);
    let entity_id = canonical_entity_id(&context, decoded).map_err(|error| error.to_string())?;
    clams_journal::JournalOrigin::new(entity_id.as_str(), decoded.fact.entity_kind().as_str())
        .map_err(|error| error.to_string())
}
