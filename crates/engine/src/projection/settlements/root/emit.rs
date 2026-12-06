#![doc = "Journals and raises issues for the records of one root correlation group."]

use super::{NativeIdentity, NativeKind, RootLightningOptions};
use crate::projection::ProjectionError;
use crate::projection::lightning_units::{Sink, Unit};
use crate::projection::settlements::{
    ArchivedJournalIssue, ArchivedJournalIssueKind, ArchivedSettlementRecord,
};
use clams_journal::lightning::{
    LightningActivity, LightningGroupKey, LightningReconcileOutcome, ResolvedLightningActivity,
    reconcile_lightning_with_presence,
};
use clams_ledger::ConnectionId;
use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr as _;

struct GroupEmitter<'a, 'sink> {
    partition: &'a str,
    correlation: &'a str,
    options: &'a RootLightningOptions,
    sink: &'a mut Sink<'sink>,
    reviewed_observations: &'a BTreeSet<String>,
}

pub(in crate::projection) struct GroupOptions<'a> {
    pub(in crate::projection) native: &'a BTreeMap<String, RootLightningOptions>,
    pub(in crate::projection) nwc:
        &'a BTreeMap<ConnectionId, crate::projection::ArchivedLightningOptions>,
    pub(in crate::projection) channels:
        &'a BTreeMap<ConnectionId, clams_journal::instruments::ChannelDirectory>,
}

#[doc = r" Journals and raises issues for the records of one correlation group of one partition."]
pub(in crate::projection) fn emit_group(
    records: &[ArchivedSettlementRecord],
    partition: &str,
    correlation: &str,
    options: &GroupOptions<'_>,
    sink: &mut Sink<'_>,
) -> Result<(), ProjectionError> {
    let rules = options
        .native
        .get(partition)
        .ok_or(ProjectionError::InvalidRequest(
            "native settlement group has no account rules",
        ))?;
    let candidates = super::candidates::group_candidates(records, rules.network, options)?;
    let mut emitter = GroupEmitter {
        partition,
        correlation,
        options: rules,
        sink,
        reviewed_observations: &candidates.reviewed_observations,
    };
    for (record, issue) in &candidates.issues {
        emitter.push_issue(record, issue)?;
    }
    for outcome in reconcile_lightning_with_presence(
        &candidates.payments,
        &candidates.invoices,
        &[],
        &candidates.unresolved,
    ) {
        emitter.emit_outcome(outcome, records, &candidates.identities)?;
    }
    Ok(())
}

impl GroupEmitter<'_, '_> {
    fn emit_outcome(
        &mut self,
        outcome: LightningReconcileOutcome,
        records: &[ArchivedSettlementRecord],
        identities: &BTreeMap<NativeIdentity, Vec<&ArchivedSettlementRecord>>,
    ) -> Result<(), ProjectionError> {
        match outcome {
            LightningReconcileOutcome::Resolved { activities, .. } => {
                for activity in activities {
                    let identity = activity_identity(activity.kind());
                    let source_records =
                        identities
                            .get(&identity)
                            .ok_or(ProjectionError::InvalidRequest(
                                "resolved native activity has no captured source record",
                            ))?;
                    self.emit_activity(&activity, source_records)?;
                }
            }
            LightningReconcileOutcome::NeedsReview { key, reason } => self.emit_source_outcome(
                &key,
                ArchivedJournalIssueKind::NeedsReview,
                &crate::projection::lightning_reason::review_reason_text(&reason),
                records,
            )?,
            LightningReconcileOutcome::Skipped { key, reason } => self.emit_source_outcome(
                &key,
                ArchivedJournalIssueKind::Skipped,
                &crate::projection::lightning_reason::skip_reason_text(&reason),
                records,
            )?,
        }
        Ok(())
    }

    fn emit_activity(
        &mut self,
        activity: &ResolvedLightningActivity,
        source_records: &[&ArchivedSettlementRecord],
    ) -> Result<(), ProjectionError> {
        let origins = source_records
            .iter()
            .map(|record| {
                clams_journal::JournalOrigin::new(
                    record.canonical_entity_id.clone(),
                    record.canonical_kind.clone(),
                )
                .or(Err(ProjectionError::InvalidRequest(
                    "invalid native journal origin",
                )))
            })
            .collect::<Result<BTreeSet<_>, _>>()?;
        if origins.len() != 1 {
            for record in source_records {
                self.push_kind(
                    record,
                    ArchivedJournalIssueKind::Failed,
                    "native settlement identity has conflicting canonical origins".to_owned(),
                )?;
            }
            return Ok(());
        }
        let origin = origins
            .into_iter()
            .next()
            .ok_or(ProjectionError::InvalidRequest(
                "native journal origin unavailable",
            ))?;
        let journalized = match clams_journal::journalize_lightning_activity(
            activity,
            self.options.asset,
            &self.options.rules,
        ) {
            Ok(journalized) => journalized,
            Err(error) => {
                for record in source_records {
                    self.push_kind(record, ArchivedJournalIssueKind::Failed, error.to_string())?;
                }
                return Ok(());
            }
        };
        let unit = Unit::Hash {
            partition: self.partition,
            correlation: self.correlation.as_bytes(),
        }
        .identity();
        let details = settlement_details(source_records);
        (self.sink.journals)(
            journalized.into_envelope(origin).with_details(details),
            Some(unit),
        )?;
        Ok(())
    }

    fn emit_source_outcome(
        &mut self,
        key: &LightningGroupKey,
        kind: ArchivedJournalIssueKind,
        detail: &str,
        records: &[ArchivedSettlementRecord],
    ) -> Result<(), ProjectionError> {
        let affected =
            super::outcome_records(key, self.options.network, self.correlation, records)?;
        for record in affected {
            if self.reviewed_observations.contains(&record.observation_id) {
                continue;
            }
            self.push_kind(record, kind, detail.to_owned())?;
        }
        Ok(())
    }

    fn push_kind(
        &mut self,
        record: &ArchivedSettlementRecord,
        kind: ArchivedJournalIssueKind,
        detail: String,
    ) -> Result<(), ProjectionError> {
        self.push_issue(
            record,
            &ArchivedJournalIssue {
                event_id: Some(record.canonical_entity_id.clone()),
                observation_id: record.observation_id.clone(),
                kind,
                detail,
                source_authority: record.source_authority.clone(),
            },
        )
    }

    fn push_issue(
        &mut self,
        record: &ArchivedSettlementRecord,
        issue: &ArchivedJournalIssue,
    ) -> Result<(), ProjectionError> {
        let connection = ConnectionId::from_str(&record.connection_id).or(Err(
            ProjectionError::InvalidRequest("invalid settlement source wallet"),
        ))?;
        self.sink.issues.push(
            &Unit::Hash {
                partition: self.partition,
                correlation: self.correlation.as_bytes(),
            },
            connection,
            issue,
        )
    }
}

fn activity_identity(activity: &LightningActivity) -> NativeIdentity {
    match activity {
        LightningActivity::Payment { payment, .. } => NativeIdentity {
            kind: NativeKind::Payment,
            wallet: payment.wallet(),
            source_id: payment.id().as_str().to_owned(),
        },
        LightningActivity::Invoice { invoice, .. } => NativeIdentity {
            kind: NativeKind::Invoice,
            wallet: invoice.wallet(),
            source_id: invoice.id().as_str().to_owned(),
        },
        LightningActivity::Forward { forward, .. } => NativeIdentity {
            kind: NativeKind::Forward,
            wallet: forward.wallet(),
            source_id: forward.id().as_str().to_owned(),
        },
    }
}

fn settlement_details(
    source_records: &[&ArchivedSettlementRecord],
) -> clams_journal::JournalSourceDetails {
    let mut details = clams_journal::JournalSourceDetails::default();
    for record in source_records {
        let candidate = match &record.fact {
            crate::projection::ArchivedSettlementFact::Invoice(fact) => {
                clams_journal::JournalSourceDetails {
                    memo: fact.description.clone(),
                    label: fact.label.clone(),
                    payment_hash: Some(bitcoin::hex::DisplayHex::to_lower_hex_string(
                        &fact.payment_hash,
                    )),
                    counterparty_address: None,
                }
            }
            crate::projection::ArchivedSettlementFact::Payment(fact) => {
                clams_journal::JournalSourceDetails {
                    memo: fact.description.clone(),
                    label: fact.label.clone(),
                    payment_hash: Some(bitcoin::hex::DisplayHex::to_lower_hex_string(
                        &fact.payment_hash,
                    )),
                    counterparty_address: None,
                }
            }
            crate::projection::ArchivedSettlementFact::NwcPayment(fact)
            | crate::projection::ArchivedSettlementFact::NwcIncomingReceipt { fact, .. } => {
                clams_journal::JournalSourceDetails {
                    memo: fact.description.clone(),
                    label: None,
                    payment_hash: fact
                        .payment_hash
                        .map(|bytes| bitcoin::hex::DisplayHex::to_lower_hex_string(&bytes)),
                    counterparty_address: None,
                }
            }
        };
        details.merge_missing(&candidate);
    }
    details
}
