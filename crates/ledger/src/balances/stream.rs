#![doc = r" Streaming balance projection and input summary."]

use super::accumulator::Accumulator;
use super::{BalanceBasis, BalanceError, BalanceKey, BalanceProjection, JournalCoverage};
use crate::{Amount, EntrySide, JournalGroup, JournalId, Timestamp};

#[doc = r" Resource counts certified by a successfully finished stream."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BalanceStreamSummary {
    #[doc = r" Number of supplied journals, including excluded journals."]
    pub journals: usize,
    #[doc = r" Number of successful samples."]
    pub samples: usize,
    #[doc = r" Total rows returned across all samples and all three views."]
    pub emitted_rows: usize,
    #[doc = r" Distinct union of opening and observed concrete keys."]
    pub balance_keys: usize,
}

impl BalanceStreamSummary {
    #[doc = r" Creates a balance stream summary from explicit counts."]
    #[must_use]
    pub const fn new(
        journals: usize,
        samples: usize,
        emitted_rows: usize,
        balance_keys: usize,
    ) -> Self {
        Self {
            journals,
            samples,
            emitted_rows,
            balance_keys,
        }
    }
}

#[doc = r" The exact sum of one side's postings to one balance key."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BalanceMovement {
    #[doc = r" Account, asset and instrument the postings belong to."]
    pub key: BalanceKey,
    #[doc = r" Debit or credit."]
    pub side: EntrySide,
    #[doc = r" Exact sum of the postings at their common precision."]
    pub amount: Amount,
}

#[doc = r" Exact accumulator for whole journals from one immutable source."]
#[doc = r""]
#[doc = r" Supply journals strictly ordered by `(timestamp, journal ID)`. The caller"]
#[doc = r" must ensure journal IDs are globally unique and the source is immutable;"]
#[doc = r" this stream retains only the last ordering key and cannot detect an ID"]
#[doc = r" repeated at a different timestamp. Before each inclusive sample, consume"]
#[doc = r" every source journal through that cutoff, including all ties. Later pushes"]
#[doc = r" at or before a sampled cutoff fail. Journals at or before an explicit opening"]
#[doc = r" may be supplied: they count toward journal totals and ordering but contribute"]
#[doc = r" neither balances nor asset precision."]
#[doc = r""]
#[doc = r" Every operational error poisons the stream. Samples are provisional until"]
#[doc = r" `finish` succeeds and the caller confirms source exhaustion. `finish` cannot"]
#[doc = r" establish exhaustion, coverage or uniqueness. Rebuild after a source error."]
#[doc = r" Memory is `O(k)` plus the last journal ID and one sampled projection, for `k`"]
#[doc = r" concrete keys; no journal history is retained. Caller ingestion must bound"]
#[doc = r" identifier bytes and already allocated journal/opening inputs. Sampling costs"]
#[doc = r" `O(k log(k + 1))`; journal accumulation costs `O(p log(k + 1))` for `p` postings."]
pub struct BalanceStream {
    accumulator: Accumulator,
    coverage: JournalCoverage,
    summary: BalanceStreamSummary,
    last: Option<(Timestamp, JournalId)>,
    sealed: Option<Timestamp>,
    poisoned: bool,
}

impl BalanceStream {
    #[doc = r" Creates a stream from its exact opening balances."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error for inconsistent opening precision or exact arithmetic."]
    pub fn try_new(
        basis: BalanceBasis<'_>,
        coverage: JournalCoverage,
    ) -> Result<Self, BalanceError> {
        let accumulator = Accumulator::new(basis)?;
        let balance_keys = accumulator.key_count();
        Ok(Self {
            accumulator,
            coverage,
            summary: BalanceStreamSummary {
                journals: 0,
                samples: 0,
                emitted_rows: 0,
                balance_keys,
            },
            last: None,
            sealed: None,
            poisoned: false,
        })
    }

    #[doc = r" Consumes one whole journal. Errors poison the stream."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects ordering violations, sealed timestamps, "]
    #[doc = r" inconsistent relevant asset precision, arithmetic overflow or poison."]
    pub fn push(&mut self, group: &JournalGroup) -> Result<(), BalanceError> {
        let journals = self.begin_journal(group.timestamp(), group.id())?;
        self.accumulator.push(group)?;
        self.end_journal(group.timestamp(), group.id(), journals);
        Ok(())
    }

    #[doc = "Consumes one journal's ordered movements without requiring this network's movements to balance."]
    #[doc = "# Errors"]
    #[doc = "Returns ordering, opening, precision or exact arithmetic failures."]
    pub fn push_journal_movements(
        &mut self,
        at: Timestamp,
        id: &JournalId,
        movements: &[BalanceMovement],
    ) -> Result<(), BalanceError> {
        let journals = self.begin_journal(at, id)?;
        if self.accumulator.after_opening(at) {
            for movement in movements {
                self.accumulator.push_movement(movement)?;
            }
        }
        self.end_journal(at, id, journals);
        Ok(())
    }

    fn begin_journal(&mut self, at: Timestamp, id: &JournalId) -> Result<usize, BalanceError> {
        self.ready()?;
        self.poisoned = true;
        if self
            .last
            .as_ref()
            .is_some_and(|(time, previous)| (at, id) <= (*time, previous))
        {
            return Err(BalanceError::StreamOrder);
        }
        if self.sealed.is_some_and(|cutoff| at <= cutoff) {
            return Err(BalanceError::PushAfterSample);
        }
        let journals = self
            .summary
            .journals
            .checked_add(1)
            .ok_or(BalanceError::CountOverflow)?;
        Ok(journals)
    }

    fn end_journal(&mut self, at: Timestamp, id: &JournalId, journals: usize) {
        self.summary.journals = journals;
        self.summary.balance_keys = self.accumulator.key_count();
        self.last = Some((at, id.clone()));
        self.poisoned = false;
    }

    #[doc = r" Consumes the pre-summed movements of `journals` whole journals at once."]
    #[doc = r""]
    #[doc = r" The caller has already restricted the journals to those after any opening and"]
    #[doc = r" through the cutoff it will sample, so no ordering is checked and no journal is"]
    #[doc = r" retained. Call it before the first sample. Errors poison the stream."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects a sealed stream,  inconsistent relevant asset"]
    #[doc = r" precision, arithmetic overflow or poison."]
    pub fn push_movements(
        &mut self,
        journals: usize,
        movements: &[BalanceMovement],
    ) -> Result<(), BalanceError> {
        self.ready()?;
        self.poisoned = true;
        if self.sealed.is_some() {
            return Err(BalanceError::PushAfterSample);
        }
        let total = journals
            .checked_add(self.summary.journals)
            .ok_or(BalanceError::CountOverflow)?;
        for movement in movements {
            self.accumulator.push_movement(movement)?;
        }
        self.summary.journals = total;
        self.summary.balance_keys = self.accumulator.key_count();
        self.poisoned = false;
        Ok(())
    }

    #[doc = r" Emits an inclusive sample after the caller consumed all journals through it."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects cutoffs before the opening or latest journal, nonincreasing"]
    #[doc = r" samples, arithmetic overflow or poison."]
    pub fn sample(&mut self, as_of: Timestamp) -> Result<BalanceProjection, BalanceError> {
        self.ready()?;
        self.poisoned = true;
        if self.sealed.is_some_and(|cutoff| as_of <= cutoff) {
            return Err(BalanceError::SampleOrder);
        }
        if self.last.as_ref().is_some_and(|(time, _)| as_of < *time) {
            return Err(BalanceError::SampleBeforeLatestJournal);
        }
        let samples = self
            .summary
            .samples
            .checked_add(1)
            .ok_or(BalanceError::CountOverflow)?;
        let emitted_rows = self
            .summary
            .emitted_rows
            .checked_add(self.accumulator.projection_row_count()?)
            .ok_or(BalanceError::CountOverflow)?;
        let projection = self.accumulator.project(as_of, self.coverage)?;
        self.summary.samples = samples;
        self.summary.emitted_rows = emitted_rows;
        self.sealed = Some(as_of);
        self.poisoned = false;
        Ok(projection)
    }

    #[doc = r" Finishes a stream; callers must independently confirm source exhaustion."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error if any earlier operation failed."]
    pub fn finish(self) -> Result<BalanceStreamSummary, BalanceError> {
        self.ready()?;
        Ok(self.summary)
    }

    const fn ready(&self) -> Result<(), BalanceError> {
        if self.poisoned {
            Err(BalanceError::StreamPoisoned)
        } else {
            Ok(())
        }
    }
}
