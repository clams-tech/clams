#![doc = "NWC candidates in root settlement and which sides an owned node already reports."]

use super::{NativeIdentity, NativeKind};
use crate::projection::settlements::{
    ArchivedJournalIssue, ArchivedSettlementFact, ArchivedSettlementRecord, ArchivedSettlementRole,
};
use crate::projection::{ArchivedLightningOptions, ProjectionError};
use clams_journal::lightning::{SettledInvoice, SettledPayment};
use clams_ledger::ConnectionId;
use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr as _;

pub(super) struct Candidates<'a> {
    pub(super) payments: Vec<SettledPayment>,
    pub(super) invoices: Vec<SettledInvoice>,
    pub(super) identities: BTreeMap<NativeIdentity, Vec<&'a ArchivedSettlementRecord>>,
    pub(super) issues: Vec<(&'a ArchivedSettlementRecord, ArchivedJournalIssue)>,
    pub(super) reviewed_observations: BTreeSet<String>,
}

#[doc = r" Which sides of a hash an owned node already reports; its records supersede NWC records of the same side."]
#[derive(Clone, Copy, Default)]
pub(super) struct OwnedSides {
    pub(super) payment: bool,
    pub(super) invoice: bool,
}

impl OwnedSides {
    pub(super) const fn of(record: &ArchivedSettlementRecord) -> Self {
        Self {
            payment: matches!(record.fact, ArchivedSettlementFact::Payment(_)),
            invoice: matches!(record.fact, ArchivedSettlementFact::Invoice(_)),
        }
    }

    pub(super) const fn merge(self, other: Self) -> Self {
        Self {
            payment: self.payment || other.payment,
            invoice: self.invoice || other.invoice,
        }
    }

    fn supersedes(self, record: &ArchivedSettlementRecord) -> bool {
        match &record.fact {
            ArchivedSettlementFact::NwcPayment(fact) => match &fact.direction {
                clams_source::NwcPaymentDirection::Outgoing => self.payment,
                clams_source::NwcPaymentDirection::Incoming => self.invoice,
                clams_source::NwcPaymentDirection::Unsupported(_) => false,
            },
            ArchivedSettlementFact::NwcIncomingReceipt { .. } => self.invoice,
            ArchivedSettlementFact::Payment(_) | ArchivedSettlementFact::Invoice(_) => false,
        }
    }
}

pub(super) fn candidates<'a>(
    records: &'a [ArchivedSettlementRecord],
    network: clams_journal::lightning::Network,
    nwc_options: &BTreeMap<ConnectionId, ArchivedLightningOptions>,
    owned: OwnedSides,
) -> Result<Candidates<'a>, ProjectionError> {
    let selected = records_by_target(records, owned)?;
    let mut result = Candidates {
        payments: Vec::new(),
        invoices: Vec::new(),
        identities: BTreeMap::new(),
        issues: Vec::new(),
        reviewed_observations: BTreeSet::new(),
    };
    for (target, selected_records) in selected {
        let source_options = nwc_options
            .get(&target)
            .ok_or(ProjectionError::InvalidRequest(
                "selected NWC source has no captured options",
            ))?;
        project_target(
            target,
            &selected_records,
            network,
            source_options,
            &mut result,
        )?;
    }
    Ok(result)
}

fn records_by_target(
    records: &[ArchivedSettlementRecord],
    owned: OwnedSides,
) -> Result<BTreeMap<ConnectionId, Vec<&ArchivedSettlementRecord>>, ProjectionError> {
    let mut selected = BTreeMap::<ConnectionId, Vec<&ArchivedSettlementRecord>>::new();
    for record in records {
        if record.role == ArchivedSettlementRole::SelectedNwc && !owned.supersedes(record) {
            let target = ConnectionId::from_str(&record.connection_id).map_err(
                ProjectionError::invalid_because("invalid NWC settlement source wallet"),
            )?;
            selected.entry(target).or_default().push(record);
        }
    }
    Ok(selected)
}

fn project_target<'a>(
    target: ConnectionId,
    selected_records: &[&'a ArchivedSettlementRecord],
    network: clams_journal::lightning::Network,
    source_options: &ArchivedLightningOptions,
    result: &mut Candidates<'a>,
) -> Result<(), ProjectionError> {
    for record in selected_records {
        let projected = super::super::nwc::project_nwc_record(record, source_options);
        if !projected.issues.is_empty() {
            result
                .reviewed_observations
                .insert(record.observation_id.clone());
            for issue in projected.issues {
                result.issues.push((record, issue));
            }
            continue;
        }
        if projected.journals.is_empty() {
            return Err(ProjectionError::InvalidRequest(
                "NWC root candidate has no validated projection",
            ));
        }
        append_settled_target(result, target, network, record)?;
    }
    Ok(())
}

fn append_settled_target<'a>(
    result: &mut Candidates<'a>,
    target: ConnectionId,
    network: clams_journal::lightning::Network,
    record: &'a ArchivedSettlementRecord,
) -> Result<(), ProjectionError> {
    let (fact, policy) = match &record.fact {
        ArchivedSettlementFact::NwcIncomingReceipt { fact, policy } => {
            (fact, Some(policy.as_ref()))
        }
        ArchivedSettlementFact::NwcPayment(fact)
            if fact.direction == clams_source::NwcPaymentDirection::Incoming =>
        {
            (fact, None)
        }
        ArchivedSettlementFact::NwcPayment(fact) => {
            let payment = crate::projection::settled_nwc_payment_network(target, fact, network)
                .map_err(ProjectionError::invalid_because(
                    "invalid NWC payment settlement",
                ))?;
            result
                .identities
                .entry(NativeIdentity {
                    kind: NativeKind::Payment,
                    wallet: target,
                    source_id: payment.id().as_str().to_owned(),
                })
                .or_default()
                .push(record);
            result.payments.push(payment);
            return Ok(());
        }
        ArchivedSettlementFact::Payment(_) | ArchivedSettlementFact::Invoice(_) => {
            return Err(ProjectionError::InvalidRequest(
                "selected NWC record contains another settlement fact",
            ));
        }
    };
    let invoice = crate::projection::settled_nwc_invoice_network(
        target,
        &record.source_id,
        fact,
        policy,
        network,
    )
    .map_err(ProjectionError::invalid_because(
        "invalid NWC receipt settlement",
    ))?;
    result
        .identities
        .entry(NativeIdentity {
            kind: NativeKind::Invoice,
            wallet: target,
            source_id: invoice.id().as_str().to_owned(),
        })
        .or_default()
        .push(record);
    result.invoices.push(invoice);
    Ok(())
}
