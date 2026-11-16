#![doc = "Builds the candidates of one root settlement correlation group."]

use super::{GroupOptions, NativeIdentity, NativeKind};
use crate::projection::settlements::{
    ArchivedJournalIssue, ArchivedSettlementFact, ArchivedSettlementRecord, ArchivedSettlementRole,
    failed_settlement_issue,
};
use crate::projection::{ProjectionError, invoice_correlation};
use bitcoin::hashes::Hash as _;
use clams_journal::lightning::{
    Network, PaymentHash, SettledInvoice, SettledPayment, SettlementCorrelation,
    UnresolvedSettlementEndpoint,
};
use clams_ledger::ConnectionId;
use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr as _;

pub(super) struct GroupCandidates<'a> {
    pub(super) payments: Vec<SettledPayment>,
    pub(super) invoices: Vec<SettledInvoice>,
    pub(super) unresolved: Vec<clams_journal::lightning::UnresolvedSettlementEndpoint>,
    pub(super) identities: BTreeMap<NativeIdentity, Vec<&'a ArchivedSettlementRecord>>,
    pub(super) issues: Vec<(&'a ArchivedSettlementRecord, ArchivedJournalIssue)>,
    pub(super) reviewed_observations: BTreeSet<String>,
}

pub(super) fn group_candidates<'a>(
    records: &'a [ArchivedSettlementRecord],
    network: Network,
    options: &GroupOptions<'_>,
) -> Result<GroupCandidates<'a>, ProjectionError> {
    let no_channels = clams_journal::instruments::ChannelDirectory::default();
    let mut candidates = GroupCandidates {
        payments: Vec::new(),
        invoices: Vec::new(),
        unresolved: Vec::new(),
        identities: BTreeMap::new(),
        issues: Vec::new(),
        reviewed_observations: BTreeSet::new(),
    };
    let mut owned = super::nwc::OwnedSides::default();
    for record in records {
        if record.role != ArchivedSettlementRole::SelectedLightning {
            continue;
        }
        owned = owned.merge(super::nwc::OwnedSides::of(record));
        let wallet = ConnectionId::from_str(&record.connection_id).or(Err(
            ProjectionError::InvalidRequest("invalid settlement source wallet"),
        ))?;
        let channels = options.channels.get(&wallet).unwrap_or(&no_channels);
        match &record.fact {
            ArchivedSettlementFact::Payment(fact) => {
                record_identity(&mut candidates, NativeKind::Payment, wallet, record);
                match crate::projection::lightning::settled_root_payment(
                    &record.source_id,
                    wallet,
                    fact,
                    network,
                )
                .map(|payment| payment.with_channel_fundings(channels))
                {
                    Ok(payment) => candidates.payments.push(payment),
                    Err(detail) => retain_invalid_candidate(
                        &mut candidates,
                        record,
                        network,
                        SettlementCorrelation::payment_hash(PaymentHash::from_byte_array(
                            fact.payment_hash,
                        )),
                        super::identity::payment_identity(wallet, &record.source_id)?,
                        detail,
                    ),
                }
            }
            ArchivedSettlementFact::Invoice(fact) => {
                record_identity(&mut candidates, NativeKind::Invoice, wallet, record);
                let correlation = invoice_correlation(fact).or(Err(
                    ProjectionError::InvalidRequest("invalid native invoice correlation"),
                ))?;
                match crate::projection::lightning::settled_group_invoice(
                    &record.source_id,
                    wallet,
                    fact,
                    network,
                    correlation.clone(),
                )
                .map(|invoice| invoice.with_channel_fundings(channels))
                {
                    Ok(invoice) => candidates.invoices.push(invoice),
                    Err(detail) => retain_invalid_candidate(
                        &mut candidates,
                        record,
                        network,
                        correlation,
                        super::identity::invoice_identity(wallet, &record.source_id)?,
                        detail,
                    ),
                }
            }
            ArchivedSettlementFact::NwcPayment(_)
            | ArchivedSettlementFact::NwcIncomingReceipt { .. } => {
                return Err(ProjectionError::InvalidRequest(
                    "native settlement spool contains a non-native fact",
                ));
            }
        }
    }
    let nwc = super::nwc::candidates(records, network, options.nwc, owned)?;
    candidates.payments.extend(nwc.payments);
    candidates.invoices.extend(nwc.invoices);
    candidates.identities.extend(nwc.identities);
    candidates.issues.extend(nwc.issues);
    candidates
        .reviewed_observations
        .extend(nwc.reviewed_observations);
    Ok(candidates)
}

fn record_identity<'a>(
    candidates: &mut GroupCandidates<'a>,
    kind: NativeKind,
    wallet: ConnectionId,
    record: &'a ArchivedSettlementRecord,
) {
    candidates
        .identities
        .entry(NativeIdentity {
            kind,
            wallet,
            source_id: record.source_id.clone(),
        })
        .or_default()
        .push(record);
}

fn retain_invalid_candidate<'a>(
    candidates: &mut GroupCandidates<'a>,
    record: &'a ArchivedSettlementRecord,
    network: Network,
    correlation: SettlementCorrelation,
    identity: clams_journal::lightning::UnresolvedEndpointIdentity,
    detail: String,
) {
    candidates
        .issues
        .push((record, failed_settlement_issue(record, detail)));
    candidates
        .reviewed_observations
        .insert(record.observation_id.clone());
    candidates
        .unresolved
        .push(UnresolvedSettlementEndpoint::new(
            network,
            correlation,
            identity,
        ));
}
