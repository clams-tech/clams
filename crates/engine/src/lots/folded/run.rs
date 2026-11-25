#![doc = "One fold of the active journal generation, advanced a journal page at a time."]

use std::collections::{BTreeMap, BTreeSet, HashMap};

use clams_ledger::{AssetId, ConnectionId, DateTime, EntrySide, JournalId, Utc};
use clams_lots::{
    CarryoverBasis, EvidenceRef, FoldEvent, Gap, InventoryLimits, LotFold, PoolScope, Valuation,
};
use clams_rates::{CurrencyPair, UtcHour};
use clams_storage_sqlite::api::PublishedGeneration;
use clams_storage_sqlite::api::journal::{JournalEvent, JournalReportQuery};

use super::super::manual::ManualTransfers;
use super::super::network::NetworkSelection;
use super::super::pegs::PegValues;
use super::{
    Folded, JournalSourceFacts, LotsError, LotsRequest, coverage, reference, scope, snapshot,
};
use crate::effective_journal::effective_journal_cow;
use crate::rates::{RateLookup, RatesError};
use crate::{CancellationToken, EngineJournalRead, EngineRead};

#[doc = r" A fold in progress: what it reads, the lots so far and the journals it could not pair."]
pub(in crate::lots) struct FoldRun<'run, 'engine> {
    read: &'run EngineRead<'engine>,
    request: &'run LotsRequest,
    cancellation: &'run CancellationToken,
    reader: EngineJournalRead<'run>,
    query: JournalReportQuery,
    slot_time: Option<DateTime<Utc>>,
    slots: BTreeMap<JournalId, JournalId>,
    manual: ManualTransfers,
    pegs: PegValues,
    pair: CurrencyPair,
    cached_rate: Option<(UtcHour, RateLookup)>,
    network: NetworkSelection,
    fold: LotFold,
    gap_events: Vec<(DateTime<Utc>, Gap)>,
    unpaired: BTreeSet<JournalId>,
    first_unpaired_at: Option<DateTime<Utc>>,
    carryover_shares: HashMap<JournalId, CarryoverBasis>,
    collect_provenance: bool,
    provenance: HashMap<JournalId, JournalSourceFacts>,
    finished: bool,
    pub(in crate::lots) generation: PublishedGeneration,
    pub(in crate::lots) scope: PoolScope,
}

impl<'run, 'engine> FoldRun<'run, 'engine> {
    #[doc = r" Selects the generation and network and prepares the first page; reads no journal yet."]
    pub(in crate::lots) fn start(
        read: &'run EngineRead<'engine>,
        request: &'run LotsRequest,
        cancellation: &'run CancellationToken,
        collect_provenance: bool,
    ) -> Result<Self, LotsError> {
        let generation =
            crate::Engine::select_active_generation_from_read(read.view(), cancellation)?;
        let network = super::super::network::select(read, request)?;
        let scope = scope(network.asset, request.basis_asset, &network.label)?;
        let reference =
            EvidenceRef::try_new(&snapshot(&generation, request.method, &network.label))?;
        let limits = InventoryLimits::try_new(usize::MAX, usize::MAX, usize::MAX, usize::MAX)?;
        let fold = LotFold::events_only(scope.clone(), request.method, reference, limits);
        let query = JournalReportQuery {
            time_to: request
                .as_of
                .and_then(|cutoff| cutoff.checked_add_signed(chrono::TimeDelta::nanoseconds(1))),
            asset_ids: network.assets.iter().copied().collect(),
            ..Default::default()
        };
        let manual = ManualTransfers::load(read.view(), &query, &network.label, &scope)?;
        Ok(Self {
            reader: EngineJournalRead::open(read, request.read_limits)?,
            pegs: PegValues::load(read, request)?,
            pair: CurrencyPair::btc_to(request.fiat.clone()),
            cached_rate: None,
            read,
            request,
            cancellation,
            query,
            slot_time: None,
            slots: BTreeMap::new(),
            manual,
            network,
            fold,
            gap_events: Vec::new(),
            unpaired: BTreeSet::new(),
            first_unpaired_at: None,
            carryover_shares: HashMap::new(),
            collect_provenance,
            provenance: HashMap::new(),
            finished: false,
            generation,
            scope,
        })
    }

    #[doc = r" The retained source network label."]
    pub(in crate::lots) fn network(&self) -> &str {
        &self.network.label
    }

    #[doc = r" Whether a lot custody identity belongs to one of this network's connections."]
    pub(in crate::lots) fn holds_custody(&self, custody: &str) -> bool {
        self.network.holds_custody(custody)
    }

    #[doc = r" Whether a journal's transfer could not be paired, so its own values are unknown. A"]
    #[doc = r" journal is marked before or while its page is folded, never later."]
    pub(in crate::lots) fn is_unpaired(&self, journal: &JournalId) -> bool {
        self.unpaired.contains(journal) || self.manual.unknown.contains(journal)
    }

    #[doc = r" Folds the next journal page and returns its lot events in causal order, or none once"]
    #[doc = r" every page is folded. Events are empty unless the run records them."]
    pub(in crate::lots) fn next_page(&mut self) -> Result<Option<Vec<FoldEvent>>, LotsError> {
        if self.finished {
            return Ok(None);
        }
        super::super::check_cancelled(self.cancellation)?;
        let page = self.reader.report_page(&self.query)?;
        let page_peers = self
            .reader
            .lightning_unit_peers(&page.items, self.request.bitcoin_asset)?;
        let mut events = page.items.iter().peekable();
        while let Some(original) = events.next() {
            super::super::check_cancelled(self.cancellation)?;
            let at = original.journal.timestamp();
            let slot = original.journal.id();
            let may_tie = events
                .peek()
                .map_or(page.next.is_some(), |next| next.journal.timestamp() == at);
            let replacement = self.slot_replacement(original, may_tie)?;
            let event = replacement.as_ref().unwrap_or(original);
            let peers_cache = replacement.is_none().then_some(&page_peers);
            self.manual.apply(event, &mut self.fold)?;
            let Some((mut input, unknown)) = super::super::lightning::input(
                &self.reader,
                peers_cache,
                event,
                self.request,
                &self.network,
                &self.manual,
            )?
            else {
                continue;
            };
            if let Some(carryover) = input.carryover.take() {
                input.carryover = super::carryover::resolve_share(
                    &self.reader,
                    event,
                    carryover,
                    self.request,
                    &self.network.assets,
                    &mut self.carryover_shares,
                )?;
            }
            let unknown = unknown || self.pegs.apply(event, &mut input);
            if unknown {
                self.unpaired.insert(event.journal.id().clone());
            }
            if unknown || self.manual.unknown.contains(event.journal.id()) {
                let event_at = event.journal.timestamp();
                self.first_unpaired_at = Some(
                    self.first_unpaired_at
                        .map_or(event_at, |earlier| earlier.min(event_at)),
                );
            }
            let before_events = self.fold.recorded_len();
            let before_gaps = self.fold.gaps().len();
            let (read, pair, cached_rate) = (self.read, &self.pair, &mut self.cached_rate);
            self.fold.apply_in_slot(&input, slot.as_str(), || {
                if unknown {
                    return Ok(Valuation::Unknown(reference("unresolved-transfer")?));
                }
                let hour =
                    UtcHour::floor_unix_seconds(input.at.timestamp()).map_err(RatesError::from)?;
                let lookup = if let Some((cached_hour, cached_lookup)) = cached_rate.as_ref()
                    && *cached_hour == hour
                {
                    cached_lookup.clone()
                } else {
                    let fetched = read
                        .exchange_rate(pair, hour)
                        .map_err(super::super::types::ValuationError::from)?;
                    *cached_rate = Some((hour, fetched.clone()));
                    fetched
                };
                super::valuation_from_lookup(pair, hour, lookup)
            })?;
            for gap in self.fold.gaps().iter().skip(before_gaps) {
                self.gap_events
                    .push((event.journal.timestamp(), gap.clone()));
            }
            if self.collect_provenance && self.fold.recorded_len() > before_events {
                self.capture_provenance(event)?;
            }
        }
        self.query.after = page.next;
        self.finished = self.query.after.is_none();
        Ok(Some(self.fold.take_events()))
    }

    fn capture_provenance(&mut self, event: &JournalEvent) -> Result<(), LotsError> {
        let id = event.journal.id();
        if self.provenance.contains_key(id) {
            return Ok(());
        }
        let Some(journal) = effective_journal_cow(event)? else {
            return Ok(());
        };
        let mut debit = BTreeSet::<ConnectionId>::new();
        let mut credit = BTreeSet::<ConnectionId>::new();
        for posting in journal.postings() {
            if self.network.assets.contains(&posting.asset_id())
                && self.request.owned_accounts.contains(&posting.account_id())
            {
                match posting.side() {
                    EntrySide::Debit => {
                        let _: bool = debit.insert(posting.connection_id());
                    }
                    EntrySide::Credit => {
                        let _: bool = credit.insert(posting.connection_id());
                    }
                }
            }
        }
        self.provenance.insert(
            id.clone(),
            JournalSourceFacts {
                event_id: event.metadata.event_id.clone(),
                kind: event.kind.clone(),
                note: event.metadata.note.clone(),
                tags: event.metadata.tags.clone(),
                debit_connections: debit.into_iter().collect(),
                credit_connections: credit.into_iter().collect(),
            },
        );
        Ok(())
    }

    fn slot_replacement(
        &mut self,
        event: &JournalEvent,
        may_tie: bool,
    ) -> Result<Option<JournalEvent>, LotsError> {
        if !self.manual.linked(event.journal.id())
            && event.origin.canonical_kind()
                != clams_source::EntityKind::OnchainTransaction.as_str()
        {
            return Ok(None);
        }
        let at = event.journal.timestamp();
        if self.slot_time != Some(at) {
            if !may_tie {
                self.slots.clear();
                return Ok(None);
            }
            self.slots = self
                .read
                .view()
                .bitcoin_journal_order(&self.network.label, at)?;
            self.slot_time = Some(at);
        }
        let Some(id) = self.slots.get(event.journal.id()) else {
            return Ok(None);
        };
        self.reader.get(id)?.map(Some).ok_or_else(|| {
            clams_storage_sqlite::api::StorageError::Corruption(
                "ordered Bitcoin journal is missing".into(),
            )
            .into()
        })
    }

    #[doc = r" Coverage state of the fold through `cutoff` (inclusive), independent of journal page size."]
    pub(in crate::lots) fn coverage_through(
        &self,
        cutoff: DateTime<Utc>,
        extra_issues: &[clams_reports::ReportIssue],
    ) -> Result<clams_reports::ReportCoverage, LotsError> {
        let gaps: Vec<Gap> = self
            .gap_events
            .iter()
            .filter(|(at, _)| *at <= cutoff)
            .map(|(_, gap)| gap.clone())
            .collect();
        let unknown = self.first_unpaired_at.is_some_and(|at| at <= cutoff);
        coverage(&self.generation, &gaps, unknown, extra_issues.to_vec())
    }

    #[doc = r" Folds any pages left and states the inventory and coverage of the whole run."]
    pub(in crate::lots) fn finish(mut self) -> Result<Folded, LotsError> {
        while self.next_page()?.is_some() {}
        let gaps = self.fold.gaps().to_vec();
        self.unpaired.extend(self.manual.unknown.iter().cloned());
        let assets: BTreeSet<AssetId> = self.network.assets.clone();
        Ok(Folded {
            coverage: coverage(
                &self.generation,
                &gaps,
                !self.unpaired.is_empty(),
                self.manual.issues(),
            )?,
            network: self.network.label,
            assets,
            root_revision: self.read.root_info()?.data_revision,
            generation: self.generation,
            scope: self.scope,
            inventory: self.fold.inventory().clone(),
            gaps,
            provenance: self.provenance,
        })
    }
}
