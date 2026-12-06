#![doc = r" Policy-driven gains ledger: decides each disposal's cost under a `GainsPolicy`, holding disposals whose matching, deferral or averaging window is still open."]
#![doc = r""]
#![doc = r" Callers feed acquisitions, disposals and custody moves in causal order. Settled disposals"]
#![doc = r" come back in that order once nothing later in the data can change them. Retained state is"]
#![doc = r" the open lots plus the events inside the widest open window or the current period;"]
#![doc = r" `finish` settles what remains as provisional. A policy schedule changes the policy at each"]
#![doc = r" cutover, as `cutover` describes."]

mod buffer;
mod cutover;
mod deferral;
mod designated;
mod entry;
mod holdings;
mod matching;
mod optimized;
mod periodic;
mod portfolio;
mod position;
mod settle;
mod snapshot;
mod types;

pub use snapshot::snapshot_basis;
pub use types::{
    CutoverIssue, CutoverProblem, DesignationProblem, DisposalTreatment, LedgerDisposal,
    LedgerError, LedgerSnapshot, MatchedBy, PortfolioTerms, RowTerms, SettledDisposal, Settlement,
};

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use clams_ledger::{Amount, Timestamp};

use cutover::Holders;

use crate::pool::Pool;
use crate::realized_gains::DisposalLeg;
use crate::{
    Acquisition, Basis, CostMethod, CustodyId, Cutover, Designation, EventId, EventKey,
    GainsPolicy, OpenLot, PolicySchedule, PoolScope, TransferId,
};
use entry::{Bucket, Entry, Pending};

#[doc = r" Settles disposals under a schedule of gains policies for one owner pool."]
#[derive(Debug, Clone)]
pub struct GainsLedger {
    policy: GainsPolicy,
    #[doc = r" Later policies not yet in force, in time order."]
    upcoming: VecDeque<Cutover>,
    #[doc = r" When the policy in force took effect; absent for the first."]
    since: Option<Timestamp>,
    #[doc = r" Holdings by custody, kept only while a later cutover needs them."]
    holders: Option<Holders>,
    cutover_issues: Vec<CutoverIssue>,
    scope: PoolScope,
    max_selections: usize,
    designations: BTreeMap<(EventId, DisposalLeg), Vec<(EventId, Amount)>>,
    unnamed: BTreeSet<(EventId, DisposalLeg)>,
    pools: BTreeMap<Option<CustodyId>, Pool>,
    transit: BTreeMap<TransferId, Vec<OpenLot>>,
    grandfathered: BTreeMap<Option<CustodyId>, Pool>,
    grandfathered_transit: BTreeMap<TransferId, Vec<OpenLot>>,
    custody_balances: BTreeMap<CustodyId, Amount>,
    custody_transit: BTreeMap<TransferId, Amount>,
    pooled: position::Pooled,
    deferred: deferral::Deferred,
    portfolio: Basis,
    buffer: VecDeque<Bucket>,
    cursor: Option<EventKey>,
}

impl GainsLedger {
    #[doc = r" Starts with no lots under the schedule's first policy. `max_selections` bounds the rows"]
    #[doc = r" of one disposal."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`LedgerError::DuplicateDesignation`] when two designations name one leg."]
    pub fn new(
        schedule: PolicySchedule,
        scope: PoolScope,
        designations: Vec<Designation>,
        max_selections: usize,
    ) -> Result<Self, LedgerError> {
        let mut by_leg = BTreeMap::new();
        for designation in designations {
            let key = (designation.disposal().clone(), designation.leg());
            if by_leg.insert(key, designation.lots().to_vec()).is_some() {
                return Err(LedgerError::DuplicateDesignation(
                    designation.disposal().as_str().to_owned(),
                ));
            }
        }
        let portfolio = Basis::Known(scope.zero_basis());
        let unnamed = by_leg.keys().cloned().collect();
        let (first, later) = schedule.into_parts();
        let mut ledger = Self {
            policy: first,
            upcoming: later.into(),
            since: None,
            holders: None,
            cutover_issues: Vec::new(),
            scope,
            max_selections,
            designations: by_leg,
            unnamed,
            pools: BTreeMap::new(),
            transit: BTreeMap::new(),
            grandfathered: BTreeMap::new(),
            grandfathered_transit: BTreeMap::new(),
            custody_balances: BTreeMap::new(),
            custody_transit: BTreeMap::new(),
            pooled: position::Pooled::default(),
            deferred: deferral::Deferred::default(),
            portfolio,
            buffer: VecDeque::new(),
            cursor: None,
        };
        if ledger.tracks_holders() {
            ledger.holders = Some(Holders::default());
        }
        Ok(ledger)
    }

    #[doc = r" The policy in force at the latest event fed."]
    #[must_use]
    pub const fn policy(&self) -> &GainsPolicy {
        &self.policy
    }

    #[doc = r" Events held until the windows or period that can change them close, plus loss-deferral"]
    #[doc = r" pieces still open and the acquisitions inside the deferral window. It is bounded by the"]
    #[doc = r" policy's widest window or period and the open lots, never by the length of the history."]
    #[must_use]
    pub fn retained(&self) -> usize {
        self.buffer
            .iter()
            .map(|bucket| bucket.entries.len())
            .sum::<usize>()
            .saturating_add(self.deferred.len())
            .saturating_add(self.pooled.recent.len())
    }

    #[doc = r" Designations this ledger has not applied to any disposal fed so far, by disposal lot"]
    #[doc = r" identity and leg: those naming no disposal leg fed while specific identification was in"]
    #[doc = r" force. After the last disposal they are the designations that never apply."]
    #[must_use]
    pub fn unused_designations(&self) -> Vec<(EventId, DisposalLeg)> {
        self.unnamed.iter().cloned().collect()
    }

    #[doc = r" Accounting unknowns raised by cutovers so far, in the order they were raised."]
    #[must_use]
    pub fn cutover_issues(&self) -> &[CutoverIssue] {
        &self.cutover_issues
    }

    #[doc = r" Adds an acquisition, possibly settling disposals whose windows it closes."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns out-of-order input, invalid designations and lot or amount failures."]
    pub fn acquire(
        &mut self,
        acquisition: Acquisition,
    ) -> Result<Vec<SettledDisposal>, LedgerError> {
        let key = acquisition.key().clone();
        self.push(key, Entry::Acquired(acquisition))
    }

    #[doc = r" Adds a disposal leg; principal precedes fee within one event."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns out-of-order input, invalid designations and lot or amount failures."]
    pub fn dispose(
        &mut self,
        disposal: LedgerDisposal,
    ) -> Result<Vec<SettledDisposal>, LedgerError> {
        let key = disposal.disposal.key().clone();
        let (funded, selected) = match &disposal.history_gap {
            Some(gap) => (
                disposal.disposal.quantity().checked_sub(gap.quantity())?,
                vec![entry::Selected {
                    selection: crate::LotSelection {
                        acquisition: (**gap).clone(),
                        quantity: gap.quantity(),
                        basis: gap.basis().clone(),
                    }
                    .into(),
                    matched_by: MatchedBy::Method,
                    adjustment: None,
                    loss_basis: None,
                    grandfathered: false,
                    portfolio: None,
                }],
            ),
            None => (disposal.disposal.quantity(), Vec::new()),
        };
        self.push(
            key,
            Entry::Disposed(Box::new(Pending {
                input: disposal,
                funded,
                unmatched: funded,
                selected,
            })),
        )
    }

    #[doc = r" Moves lots between custodies at one event; only a custody-scope policy tracks it."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns out-of-order input, insufficient lots and amount failures."]
    pub fn transfer(
        &mut self,
        key: EventKey,
        from: CustodyId,
        to: CustodyId,
        quantity: Amount,
    ) -> Result<Vec<SettledDisposal>, LedgerError> {
        self.push(key, Entry::Moved { from, to, quantity })
    }

    #[doc = r" Moves lots from a custody into transit under a transfer identity."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns out-of-order input, insufficient lots and amount failures."]
    pub fn depart(
        &mut self,
        key: EventKey,
        transfer: TransferId,
        from: CustodyId,
        quantity: Amount,
    ) -> Result<Vec<SettledDisposal>, LedgerError> {
        self.push(
            key,
            Entry::Departed {
                transfer,
                from,
                quantity,
            },
        )
    }

    #[doc = r" Moves a transfer's lots out of transit into the arriving custody."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns out-of-order input or [`LedgerError::MissingTransfer`]."]
    pub fn arrive(
        &mut self,
        key: EventKey,
        transfer: TransferId,
        to: CustodyId,
    ) -> Result<Vec<SettledDisposal>, LedgerError> {
        self.push(key, Entry::Arrived { transfer, to })
    }

    #[doc = r" Settles every held disposal with the data seen so far, as provisional."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid designations and lot or amount failures."]
    pub fn finish(mut self) -> Result<Vec<SettledDisposal>, LedgerError> {
        self.advance(None, Settlement::Provisional)
    }

    fn push(&mut self, key: EventKey, entry: Entry) -> Result<Vec<SettledDisposal>, LedgerError> {
        if self.cursor.as_ref().is_some_and(|cursor| &key < cursor) {
            return Err(LedgerError::OutOfOrder);
        }
        let at = key.at();
        let mut settled = self.cut_over_through(at)?;
        if let Entry::Disposed(pending) = &entry
            && matches!(
                self.policy.method(),
                CostMethod::SpecificIdentification { .. }
            )
        {
            self.unnamed.remove(&(key.id().clone(), pending.input.leg));
        }
        if let Some(holders) = &mut self.holders {
            holders.record(&entry)?;
        }
        self.track_custody(&entry)?;
        self.cursor = Some(key);
        let Some(index) = self.bucket_index(at) else {
            settled.extend(self.process(entry, &mut VecDeque::new(), Settlement::Final)?);
            return Ok(settled);
        };
        if self
            .buffer
            .back()
            .is_some_and(|bucket| bucket.index < index)
        {
            settled.extend(self.advance(index.checked_sub(1), Settlement::Final)?);
        }
        self.hold(index, entry)?;
        Ok(settled)
    }

    #[doc = r" The day or period that holds `at`, or none when every event settles at once."]
    fn bucket_index(&self, at: Timestamp) -> Option<i64> {
        if let CostMethod::PeriodicAverage(period) = self.policy.method() {
            return Some(self.policy.period(at, period));
        }
        (!self.policy.matching().is_empty() || self.policy.deferral().is_some())
            .then(|| self.policy.day(at))
    }

    fn location(&self, custody: &CustodyId) -> Option<CustodyId> {
        match self.policy.scope() {
            crate::SelectionScope::Pool => None,
            crate::SelectionScope::Custody => Some(custody.clone()),
        }
    }
}
