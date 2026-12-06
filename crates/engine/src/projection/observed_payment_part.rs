#![doc = "Projects successful observed payment parts into journals."]

use super::{
    ArchivedLightningOptions, ArchivedLightningProjection, EntityStatus, failed_projection,
    observation_label,
};
use crate::connections::archived_record::ArchivedRecord;
use clams_journal::{
    JournalOrigin, journalize_observed_payment_part,
    lightning::{ObservedPaymentPart, PaymentAmountsMsats, PaymentPartId, SettlementAssetLocation},
};
use clams_source::ObservedPaymentPartFact;

pub(super) fn project(
    record: &ArchivedRecord,
    fact: &ObservedPaymentPartFact,
    origin: &JournalOrigin,
    options: &ArchivedLightningOptions,
) -> ArchivedLightningProjection {
    let observation = observation_label(record);
    let authority = match super::archived_issue::source_authority_or_failure(record, &observation) {
        Ok(authority) => authority,
        Err(failed) => return failed,
    };
    match fact.status {
        EntityStatus::Pending | EntityStatus::Failed => {
            return ArchivedLightningProjection {
                journals: Vec::new(),
                issues: Vec::new(),
            };
        }
        EntityStatus::Unresolved | EntityStatus::Absent => {
            return super::settlements::review_projection(
                Some(origin.canonical_entity_id().to_owned()),
                observation,
                "payment part has no authoritative successful settlement".into(),
                authority,
            );
        }
        EntityStatus::Complete => {}
    }
    let Some(principal) = fact.principal else {
        return super::settlements::review_projection(
            Some(origin.canonical_entity_id().to_owned()),
            observation,
            "successful payment part has unknown principal and routing-fee allocation".into(),
            authority,
        );
    };
    let part = prepare(record, fact, principal, options.network);
    let result = part.and_then(|part| {
        journalize_observed_payment_part(&part, options.asset, &options.rules)
            .map_err(|error| error.to_string())
    });
    match result {
        Ok(activity) => {
            let details = clams_journal::JournalSourceDetails {
                memo: fact.description.clone(),
                label: fact.label.clone(),
                payment_hash: Some(bitcoin::hex::DisplayHex::to_lower_hex_string(
                    &fact.payment_hash,
                )),
                counterparty_address: None,
            };
            ArchivedLightningProjection {
                journals: vec![activity.into_envelope(origin.clone()).with_details(details)],
                issues: Vec::new(),
            }
        }
        Err(detail) => failed_projection(
            Some(origin.canonical_entity_id().to_owned()),
            observation,
            detail,
            authority,
        ),
    }
}

pub(crate) fn prepare(
    record: &ArchivedRecord,
    fact: &ObservedPaymentPartFact,
    principal: clams_source::ExactAmount,
    network: clams_journal::lightning::Network,
) -> Result<ObservedPaymentPart, String> {
    let principal = super::lightning::amount_msats(principal)?;
    let gross = super::lightning::amount_msats(fact.amount_sent)?;
    let fee = gross
        .checked_sub(principal)
        .ok_or_else(|| "payment part gross amount is below its principal".to_owned())?;
    let settled_at = fact
        .completed_at
        .ok_or_else(|| "successful payment part has no completion timestamp".to_owned())?;
    ObservedPaymentPart::try_new(
        network,
        PaymentPartId::new(record.source_id.as_str()).map_err(|error| error.to_string())?,
        record.connection_id,
        super::lightning::ledger_timestamp(settled_at)?,
        PaymentAmountsMsats { principal, fee },
        SettlementAssetLocation::Lightning,
    )
    .map_err(|error| error.to_string())
}

#[doc = r" The payment a successful part with a known principal stands for on its own, if it is one."]
pub(crate) fn as_payment(
    fact: &ObservedPaymentPartFact,
) -> Result<Option<clams_source::PaymentFact>, String> {
    let (Some(principal), Some(completed_at), EntityStatus::Complete) =
        (fact.principal, fact.completed_at, fact.status)
    else {
        return Ok(None);
    };
    let fee = fact
        .amount_sent
        .into_amount()
        .checked_sub(principal.into_amount())
        .map_err(|error| error.to_string())?;
    Ok(Some(clams_source::PaymentFact {
        payment_index: Some(fact.created_index),
        payment_hash: fact.payment_hash,
        payment_address: None,
        group_id: Some(fact.group_id),
        principal,
        fee: fee.into(),
        gross: fact.amount_sent,
        created_at: fact.created_at,
        completed_at: Some(completed_at),
        status: EntityStatus::Complete,
        preimage: fact.preimage,
        payment_request: None,
        description: fact.description.clone(),
        label: fact.label.clone(),
        attempts: Vec::new(),
    }))
}
