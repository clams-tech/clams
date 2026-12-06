#![doc = "Projects one NWC record into incoming or outgoing journals."]

use super::super::{
    ArchivedJournalIssue, ArchivedJournalIssueKind, ArchivedLightningOptions,
    ArchivedLightningProjection, ArchivedSettlementFact, ArchivedSettlementRecord, ConnectionId,
    collect_lightning_outcomes, journalize_lightning, settled_nwc_invoice, settled_nwc_payment,
};
use std::str::FromStr as _;

pub(super) fn project_nwc_record(
    record: &ArchivedSettlementRecord,
    options: &ArchivedLightningOptions,
) -> ArchivedLightningProjection {
    match &record.fact {
        ArchivedSettlementFact::NwcIncomingReceipt { fact, policy } => {
            project_incoming(record, fact, Some(policy), options)
        }
        ArchivedSettlementFact::NwcPayment(fact)
            if fact.direction == clams_source::NwcPaymentDirection::Incoming
                && matches!(
                    fact.eligibility(),
                    clams_source::NwcPaymentEligibility::Eligible
                ) =>
        {
            project_incoming(record, fact, None, options)
        }
        ArchivedSettlementFact::NwcPayment(fact) => project_outgoing(record, fact, options),
        ArchivedSettlementFact::Invoice(_) | ArchivedSettlementFact::Payment(_) => {
            empty_projection()
        }
    }
}

fn project_incoming(
    record: &ArchivedSettlementRecord,
    fact: &clams_source::NwcPaymentFact,
    policy: Option<&crate::nwc_receipt_policy::NwcReceiptPolicyEntry>,
    options: &ArchivedLightningOptions,
) -> ArchivedLightningProjection {
    let connection = match ConnectionId::from_str(&record.connection_id) {
        Ok(connection) => connection,
        Err(error) => {
            return issue(
                record,
                ArchivedJournalIssueKind::Failed,
                error.to_string(),
                record.source_authority.clone(),
            );
        }
    };
    let origin = match clams_journal::JournalOrigin::new(
        &record.canonical_entity_id,
        &record.canonical_kind,
    ) {
        Ok(origin) => origin,
        Err(error) => {
            return issue(
                record,
                ArchivedJournalIssueKind::Failed,
                error.to_string(),
                record.source_authority.clone(),
            );
        }
    };
    let invoice = match settled_nwc_invoice(connection, &record.source_id, fact, policy, options) {
        Ok(invoice) => invoice,
        Err(detail) => {
            return issue(
                record,
                ArchivedJournalIssueKind::NeedsReview,
                detail,
                record.source_authority.clone(),
            );
        }
    };
    let mut projection = collect_lightning_outcomes(
        &record.observation_id,
        &origin,
        journalize_lightning(&[], &[invoice], &[], options.asset, &options.rules),
        record.source_authority.as_ref(),
    );
    attach_nwc_details(&mut projection, fact);
    projection
}

fn project_outgoing(
    record: &ArchivedSettlementRecord,
    fact: &clams_source::NwcPaymentFact,
    options: &ArchivedLightningOptions,
) -> ArchivedLightningProjection {
    let authority = record.source_authority.clone();
    if let clams_source::NwcPaymentEligibility::NeedsReview(issues) = fact.eligibility() {
        return issue(
            record,
            ArchivedJournalIssueKind::NeedsReview,
            format!(
                "NWC payment requires review: {}",
                super::nwc_issue_text::issues_text(&issues)
            ),
            authority,
        );
    }
    let connection = match ConnectionId::from_str(&record.connection_id) {
        Ok(connection) => connection,
        Err(error) => {
            return issue(
                record,
                ArchivedJournalIssueKind::Failed,
                error.to_string(),
                authority,
            );
        }
    };
    let origin = match clams_journal::JournalOrigin::new(
        &record.canonical_entity_id,
        &record.canonical_kind,
    ) {
        Ok(origin) => origin,
        Err(error) => {
            return issue(
                record,
                ArchivedJournalIssueKind::Failed,
                error.to_string(),
                authority,
            );
        }
    };
    let payment = match settled_nwc_payment(connection, fact, options) {
        Ok(payment) => payment,
        Err(detail) => return issue(record, ArchivedJournalIssueKind::Failed, detail, authority),
    };
    let mut projection = collect_lightning_outcomes(
        &record.observation_id,
        &origin,
        journalize_lightning(&[payment], &[], &[], options.asset, &options.rules),
        record.source_authority.as_ref(),
    );
    attach_nwc_details(&mut projection, fact);
    projection
}

fn attach_nwc_details(
    projection: &mut ArchivedLightningProjection,
    fact: &clams_source::NwcPaymentFact,
) {
    let details = clams_journal::JournalSourceDetails {
        memo: fact.description.clone(),
        label: None,
        payment_hash: fact
            .payment_hash
            .map(|bytes| bitcoin::hex::DisplayHex::to_lower_hex_string(&bytes)),
        counterparty_address: None,
    };
    projection.journals = std::mem::take(&mut projection.journals)
        .into_iter()
        .map(|env| env.with_details(details.clone()))
        .collect();
}

fn issue(
    record: &ArchivedSettlementRecord,
    kind: ArchivedJournalIssueKind,
    detail: String,
    source_authority: Option<String>,
) -> ArchivedLightningProjection {
    ArchivedLightningProjection {
        journals: Vec::new(),
        issues: vec![ArchivedJournalIssue {
            event_id: Some(record.canonical_entity_id.clone()),
            observation_id: record.observation_id.clone(),
            kind,
            detail,
            source_authority,
        }],
    }
}

const fn empty_projection() -> ArchivedLightningProjection {
    ArchivedLightningProjection {
        journals: Vec::new(),
        issues: Vec::new(),
    }
}
