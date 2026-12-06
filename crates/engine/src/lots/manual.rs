#![doc = "Applies resolved user correspondences in departure-first order and retains unknown legs."]

use std::collections::{BTreeMap, BTreeSet};

use bitcoin::hashes::{Hash as _, HashEngine as _, sha256};
use clams_journal::decisions::{LinkedTransferMatch, TransferLinkStatus, TransferTerms};
use clams_ledger::{Amount, EntrySide, JournalId};
use clams_lots::{
    CustodyId, EventId, EventKey, EvidenceRef, JournalInput, LotError, LotFold, PoolScope,
    PostingInput, TransferEndpoint, TransferId, TransferPlan,
};
use clams_storage_sqlite::api::journal::JournalEvent;
use uuid::Uuid;

use super::{LotsError, LotsRequest, postings};
use clams_reports::{ReportIssue, ReportIssueKind};
use clams_storage_sqlite::api::journal::JournalReportQuery;

enum TransferOrigin {
    Manual(clams_storage_sqlite::api::TransferLinkId),
    Linked(JournalId),
}

struct TransferSpec<'a> {
    id: Uuid,
    from: &'a JournalId,
    to: &'a JournalId,
    origin: TransferOrigin,
    terms: TransferTerms,
}

struct ScheduledTransfer {
    from_journal: JournalId,
    to_journal: JournalId,
    origin: TransferOrigin,
    plan: TransferPlan,
    depart_on: JournalId,
    arrive_on: JournalId,
}

pub(super) struct ManualTransfers {
    plans: BTreeMap<Uuid, ScheduledTransfer>,
    issues: Vec<ReportIssue>,
    failed_issues: Vec<ReportIssue>,
    by_journal: BTreeMap<JournalId, Vec<Uuid>>,
    pub(super) unknown: BTreeSet<JournalId>,
}

impl ManualTransfers {
    pub(super) fn load(
        view: &clams_storage_sqlite::SqliteReadView,
        query: &JournalReportQuery,
        network: &str,
        scope: &PoolScope,
    ) -> Result<Self, LotsError> {
        let mut transfers = Self {
            plans: BTreeMap::new(),
            issues: Vec::new(),
            failed_issues: Vec::new(),
            by_journal: BTreeMap::new(),
            unknown: BTreeSet::new(),
        };
        for resolved in view.transfer_links()? {
            if !crate::transfer_links::relevant(resolved, query, Some(network)) {
                continue;
            }
            match resolved.status {
                TransferLinkStatus::Active(terms) => {
                    if !crate::transfer_links::same_pool(resolved, terms, network) {
                        continue;
                    }
                    let id = Uuid::from_bytes(resolved.link.id.to_bytes());
                    transfers.insert_scheduled(
                        view,
                        network,
                        scope,
                        TransferSpec {
                            id,
                            from: &resolved.link.from.journal_id,
                            to: &resolved.link.to.journal_id,
                            origin: TransferOrigin::Manual(resolved.link.id),
                            terms,
                        },
                    )?;
                }
                TransferLinkStatus::Inactive(reason) => {
                    if resolved.endpoints.iter().flatten().any(|facts| {
                        facts.excluded || (facts.account_override.is_some() && facts.counterparty)
                    }) {
                        continue;
                    }
                    transfers.mark_unknown_pair(
                        &resolved.link.from.journal_id,
                        &resolved.link.to.journal_id,
                    );
                    transfers.issues.push(ReportIssue::try_new(
                        &format!("transfer-link:{}", resolved.link.id),
                        ReportIssueKind::NeedsReview,
                        &format!("transfer link {} cannot apply: {reason}", resolved.link.id),
                    )?);
                }
            }
        }
        for matched in view.linked_transfer_matches(network)? {
            if !linked_match_relevant(&matched, query) {
                continue;
            }
            let id = linked_transfer_id(&matched);
            transfers.insert_scheduled(
                view,
                network,
                scope,
                TransferSpec {
                    id,
                    from: &matched.departure.journal_id,
                    to: &matched.arrival.journal_id,
                    origin: TransferOrigin::Linked(matched.departure.journal_id.clone()),
                    terms: matched.terms,
                },
            )?;
        }
        for ids in transfers.by_journal.values_mut() {
            ids.sort_unstable();
            ids.dedup();
        }
        Ok(transfers)
    }

    fn insert_scheduled(
        &mut self,
        view: &clams_storage_sqlite::SqliteReadView,
        network: &str,
        scope: &PoolScope,
        spec: TransferSpec<'_>,
    ) -> Result<(), LotsError> {
        let departure = view.bitcoin_journal_order(network, spec.terms.departure_at)?;
        let arrival = if spec.terms.arrival_at == spec.terms.departure_at {
            None
        } else {
            Some(view.bitcoin_journal_order(network, spec.terms.arrival_at)?)
        };
        let from_slot = slot_for(&departure, spec.from);
        let to_slot = slot_for(arrival.as_ref().unwrap_or(&departure), spec.to);
        let id = spec.id;
        let from = spec.from;
        let to = spec.to;
        let scheduled = schedule(spec, scope, [from_slot, to_slot])?;
        for journal_id in [from, to].into_iter().collect::<BTreeSet<_>>() {
            self.by_journal
                .entry(journal_id.clone())
                .or_default()
                .push(id);
        }
        self.plans.insert(id, scheduled);
        Ok(())
    }

    pub(super) fn linked(&self, journal: &JournalId) -> bool {
        self.by_journal.contains_key(journal)
    }

    pub(super) fn issues(&self) -> Vec<ReportIssue> {
        let mut issues = self.issues.clone();
        issues.extend(self.failed_issues.iter().cloned());
        issues
    }

    fn mark_unknown_pair(&mut self, from: &JournalId, to: &JournalId) {
        self.unknown.extend([from.clone(), to.clone()]);
    }

    pub(super) fn apply(
        &mut self,
        event: &JournalEvent,
        fold: &mut LotFold,
    ) -> Result<(), LotsError> {
        let mut failed = Vec::new();
        for id in self
            .by_journal
            .get(event.journal.id())
            .into_iter()
            .flatten()
        {
            let Some(scheduled) = self.plans.get(id) else {
                continue;
            };
            let depart = event.journal.id() == &scheduled.depart_on;
            let arrive = event.journal.id() == &scheduled.arrive_on;
            if depart {
                match fold.depart(scheduled.plan.clone()) {
                    Ok(_) => {}
                    Err(LotError::InsufficientCustodyBalance) => {
                        failed.push(*id);
                        continue;
                    }
                    Err(error) => return Err(error.into()),
                }
            }
            if arrive {
                fold.arrive(scheduled.plan.clone())?;
            }
        }
        for id in failed {
            if let Some(scheduled) = self.plans.remove(&id) {
                self.mark_unknown_pair(&scheduled.from_journal, &scheduled.to_journal);
                self.failed_issues
                    .push(insufficient_balance_issue(&scheduled.origin)?);
            }
        }
        Ok(())
    }

    pub(super) fn input_for(
        &self,
        event: &JournalEvent,
        journal: &clams_ledger::JournalGroup,
        request: &LotsRequest,
        assets: &BTreeSet<clams_ledger::AssetId>,
    ) -> Result<Option<(JournalInput, bool)>, LotsError> {
        let Some(mut input) = postings::journal_input(journal, request, &event.metadata, assets)?
        else {
            return Ok(None);
        };
        for id in self.by_journal.get(journal.id()).into_iter().flatten() {
            let Some(scheduled) = self.plans.get(id) else {
                continue;
            };
            let plan = &scheduled.plan;
            for (id, endpoint, side) in [
                (&scheduled.from_journal, plan.departure(), EntrySide::Debit),
                (&scheduled.to_journal, plan.arrival(), EntrySide::Credit),
            ] {
                if id == journal.id() {
                    input.postings.push(PostingInput {
                        custody: endpoint.custody_id().as_str().to_owned(),
                        side,
                        amount: plan.principal(),
                        owned: true,
                        fee: false,
                    });
                }
            }
        }
        let unknown = self.unknown.contains(journal.id());
        if unknown {
            input.price_override = None;
            input.settled = None;
            input.proceeds = None;
            input.fiat_fee = None;
            input.treatment = clams_lots::DisposalTreatment::Taxable;
            input.carryover = None;
        }
        Ok(Some((input, unknown)))
    }
}

fn linked_match_relevant(matched: &LinkedTransferMatch, query: &JournalReportQuery) -> bool {
    (query.asset_ids.is_empty() || query.asset_ids.contains(&matched.terms.asset))
        && [matched.terms.departure_at, matched.terms.arrival_at]
            .into_iter()
            .any(|at| {
                query.time_from.is_none_or(|from| at >= from)
                    && query.time_to.is_none_or(|to| at < to)
            })
}

fn linked_transfer_id(matched: &LinkedTransferMatch) -> Uuid {
    let mut engine = sha256::Hash::engine();
    for part in [
        "clams:txid-transfer:v1",
        matched.departure.journal_id.as_str(),
        matched.departure.line_id.as_str(),
        matched.arrival.journal_id.as_str(),
        matched.arrival.line_id.as_str(),
    ] {
        let length = u64::try_from(part.len()).unwrap_or(u64::MAX);
        engine.input(&length.to_be_bytes());
        engine.input(part.as_bytes());
    }
    let digest = sha256::Hash::from_engine(engine).to_byte_array();
    let mut bytes = [0_u8; 16];
    for (dst, src) in bytes.iter_mut().zip(digest.iter()) {
        *dst = *src;
    }
    Uuid::from_bytes(bytes)
}

fn insufficient_balance_issue(origin: &TransferOrigin) -> Result<ReportIssue, LotsError> {
    match origin {
        TransferOrigin::Manual(id) => Ok(ReportIssue::try_new(
            &format!("transfer-link:{id}"),
            ReportIssueKind::NeedsReview,
            &format!(
                "transfer link {id} has insufficient custody balance; import earlier funding history or choose a funded departure"
            ),
        )?),
        TransferOrigin::Linked(journal_id) => Ok(ReportIssue::try_new(
            &format!("linked-transfer:{journal_id}"),
            ReportIssueKind::NeedsReview,
            &format!(
                "linked transfer from {journal_id} has insufficient custody balance; import earlier funding history"
            ),
        )?),
    }
}

fn slot_for<'a>(
    slots: &'a BTreeMap<JournalId, JournalId>,
    journal: &'a JournalId,
) -> &'a JournalId {
    slots
        .iter()
        .find(|(_, id)| *id == journal)
        .map_or(journal, |(slot, _)| slot)
}

fn schedule(
    spec: TransferSpec<'_>,
    scope: &PoolScope,
    slots: [&JournalId; 2],
) -> Result<ScheduledTransfer, LotsError> {
    let TransferSpec {
        id,
        from,
        to,
        origin,
        terms,
    } = spec;
    let (depart_at, arrive_at, depart_on, arrive_on, from_slot, to_slot) =
        match terms.departure_at.cmp(&terms.arrival_at) {
            std::cmp::Ordering::Less => (
                terms.departure_at,
                terms.arrival_at,
                from,
                to,
                slots[0],
                slots[1],
            ),
            std::cmp::Ordering::Equal => {
                let first = if slots[0] <= slots[1] { from } else { to };
                let first_slot = slots[0].min(slots[1]);
                (
                    terms.departure_at,
                    terms.arrival_at,
                    first,
                    first,
                    first_slot,
                    first_slot,
                )
            }
            std::cmp::Ordering::Greater => (
                terms.arrival_at,
                terms.arrival_at,
                to,
                to,
                slots[1],
                slots[1],
            ),
        };
    let (from_connection, from_account) = terms.departure_custody;
    let (to_connection, to_account) = terms.arrival_custody;
    let plan = TransferPlan::try_new(
        TransferId::try_new(&id.to_string())?,
        scope.id().clone(),
        EvidenceRef::try_new(&format!("journal:{from}"))?,
        TransferEndpoint::try_new(
            EventKey::new(
                depart_at,
                EventId::try_new(&format!("{depart_on} 0000:{id}:0"))?,
            )
            .ordered_as(EventId::try_new(&format!("{from_slot} 0000:{id}:0"))?),
            CustodyId::try_new(&super::custody::custody_text(from_connection, from_account))?,
            Amount::from_msats(0),
        )?,
        TransferEndpoint::try_new(
            EventKey::new(
                arrive_at,
                EventId::try_new(&format!("{arrive_on} 0000:{id}:1"))?,
            )
            .ordered_as(EventId::try_new(&format!("{to_slot} 0000:{id}:1"))?),
            CustodyId::try_new(&super::custody::custody_text(to_connection, to_account))?,
            Amount::from_msats(0),
        )?,
        terms.principal,
    )?;
    Ok(ScheduledTransfer {
        from_journal: from.clone(),
        to_journal: to.clone(),
        origin,
        plan,
        depart_on: depart_on.clone(),
        arrive_on: arrive_on.clone(),
    })
}
