#![doc = "Applies resolved user correspondences in departure-first order and retains unknown legs."]

use std::collections::{BTreeMap, BTreeSet};

use clams_journal::decisions::{TransferLinkStatus, TransferTerms};
use clams_ledger::{Amount, EntrySide, JournalId, Uuid};
use clams_lots::{
    CustodyId, EventId, EventKey, EvidenceRef, JournalInput, LotError, LotFold, PoolScope,
    PostingInput, TransferEndpoint, TransferId, TransferPlan,
};
use clams_storage_sqlite::api::{journal::JournalEvent, transfer_links::TransferLink};

use super::{LotsError, LotsRequest, postings};
use clams_reports::{ReportIssue, ReportIssueKind};
use clams_storage_sqlite::api::journal::JournalReportQuery;

pub(super) struct ManualTransfers {
    plans: BTreeMap<Uuid, (TransferLink, TransferPlan)>,
    issues: Vec<ReportIssue>,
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
            by_journal: BTreeMap::new(),
            unknown: BTreeSet::new(),
        };
        for resolved in view.transfer_links()? {
            if !crate::transfer_links::relevant(resolved, query, Some(network)) {
                continue;
            }
            match resolved.status {
                TransferLinkStatus::Active(terms) => {
                    let departure = view.bitcoin_journal_order(network, terms.departure_at)?;
                    let arrival = if terms.arrival_at == terms.departure_at {
                        None
                    } else {
                        Some(view.bitcoin_journal_order(network, terms.arrival_at)?)
                    };
                    let plan = plan(
                        &resolved.link,
                        terms,
                        scope,
                        [
                            slot_for(&departure, &resolved.link.from.journal_id),
                            slot_for(
                                arrival.as_ref().unwrap_or(&departure),
                                &resolved.link.to.journal_id,
                            ),
                        ],
                    )?;
                    for id in [&resolved.link.from.journal_id, &resolved.link.to.journal_id]
                        .into_iter()
                        .collect::<BTreeSet<_>>()
                    {
                        transfers
                            .by_journal
                            .entry(id.clone())
                            .or_default()
                            .push(resolved.link.id);
                    }
                    transfers
                        .plans
                        .insert(resolved.link.id, (resolved.link.clone(), plan));
                }
                TransferLinkStatus::Inactive(reason) => {
                    if resolved.endpoints.iter().flatten().any(|facts| {
                        facts.excluded || (facts.account_override.is_some() && facts.counterparty)
                    }) {
                        continue;
                    }
                    transfers.mark_unknown(&resolved.link);
                    transfers.issues.push(ReportIssue::try_new(
                        &format!("transfer-link:{}", resolved.link.id),
                        ReportIssueKind::NeedsReview,
                        &format!("transfer link {} cannot apply: {reason}", resolved.link.id),
                    )?);
                }
            }
        }
        Ok(transfers)
    }

    pub(super) fn linked(&self, journal: &JournalId) -> bool {
        self.by_journal.contains_key(journal)
    }

    pub(super) fn issues(&self) -> Result<Vec<ReportIssue>, LotsError> {
        let mut issues = self.issues.clone();
        issues.extend(self.by_journal
            .values()
            .flatten()
            .filter(|id| !self.plans.contains_key(id))
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|id| ReportIssue::try_new(
                &format!("transfer-link:{id}"),
                ReportIssueKind::NeedsReview,
                &format!("transfer link {id} has insufficient custody balance; import earlier funding history or choose a funded departure"),
            ).map_err(Into::into))
            .collect::<Result<Vec<_>, LotsError>>()?);
        Ok(issues)
    }

    fn mark_unknown(&mut self, link: &TransferLink) {
        self.unknown
            .extend([link.from.journal_id.clone(), link.to.journal_id.clone()]);
    }

    pub(super) fn apply(
        &mut self,
        event: &JournalEvent,
        fold: &mut LotFold,
        slots: &BTreeMap<JournalId, JournalId>,
    ) -> Result<(), LotsError> {
        let mut failed = Vec::new();
        for id in self
            .by_journal
            .get(event.journal.id())
            .into_iter()
            .flatten()
        {
            let Some((link, plan)) = self.plans.get(id) else {
                continue;
            };
            let [departure, arrival] = scheduled(
                link,
                plan.departure().key().at(),
                plan.arrival().key().at(),
                slot_for(slots, &link.from.journal_id) <= slot_for(slots, &link.to.journal_id),
            );
            let depart = event.journal.id() == departure;
            let arrive = event.journal.id() == arrival;
            if depart {
                match fold.depart(plan.clone()) {
                    Ok(_) => {}
                    Err(LotError::InsufficientCustodyBalance) => {
                        failed.push(*id);
                        continue;
                    }
                    Err(error) => return Err(error.into()),
                }
            }
            if arrive {
                fold.arrive(plan.clone())?;
            }
        }
        for id in failed {
            if let Some((link, _)) = self.plans.remove(&id) {
                self.mark_unknown(&link);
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
            let Some((link, plan)) = self.plans.get(id) else {
                continue;
            };
            for (id, endpoint, side) in [
                (&link.from.journal_id, plan.departure(), EntrySide::Debit),
                (&link.to.journal_id, plan.arrival(), EntrySide::Credit),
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

fn slot_for<'a>(
    slots: &'a BTreeMap<JournalId, JournalId>,
    journal: &'a JournalId,
) -> &'a JournalId {
    slots
        .iter()
        .find(|(_, id)| *id == journal)
        .map_or(journal, |(slot, _)| slot)
}

fn plan(
    link: &TransferLink,
    terms: TransferTerms,
    scope: &PoolScope,
    slots: [&JournalId; 2],
) -> Result<TransferPlan, LotsError> {
    let [from, to] = scheduled(
        link,
        terms.departure_at,
        terms.arrival_at,
        link.from.journal_id <= link.to.journal_id,
    );
    let [from_slot, to_slot] = if terms.departure_at == terms.arrival_at {
        let first = slots[0].min(slots[1]);
        [first, first]
    } else {
        slots
    };
    let (from_connection, from_account) = terms.departure_custody;
    let (to_connection, to_account) = terms.arrival_custody;
    Ok(TransferPlan::try_new(
        TransferId::try_new(&link.id.to_string())?,
        scope.id().clone(),
        EvidenceRef::try_new(&format!("journal:{}", link.from.journal_id))?,
        TransferEndpoint::try_new(
            EventKey::new(
                terms.departure_at,
                EventId::try_new(&format!("{from} 0000:{}:0", link.id))?,
            )
            .ordered_as(EventId::try_new(&format!(
                "{from_slot} 0000:{}:0",
                link.id
            ))?),
            CustodyId::try_new(&super::custody::custody_text(from_connection, from_account))?,
            Amount::from_msats(0),
        )?,
        TransferEndpoint::try_new(
            EventKey::new(
                terms.arrival_at,
                EventId::try_new(&format!("{to} 0000:{}:1", link.id))?,
            )
            .ordered_as(EventId::try_new(&format!("{to_slot} 0000:{}:1", link.id))?),
            CustodyId::try_new(&super::custody::custody_text(to_connection, to_account))?,
            Amount::from_msats(0),
        )?,
        terms.principal,
    )?)
}

fn scheduled(
    link: &TransferLink,
    departure_at: clams_ledger::DateTime<clams_ledger::Utc>,
    arrival_at: clams_ledger::DateTime<clams_ledger::Utc>,
    from_first: bool,
) -> [&JournalId; 2] {
    if departure_at == arrival_at {
        let first = if from_first {
            &link.from.journal_id
        } else {
            &link.to.journal_id
        };
        [first, first]
    } else {
        [&link.from.journal_id, &link.to.journal_id]
    }
}
