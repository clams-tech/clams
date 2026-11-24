#![doc = r" Holding events by calendar day or period and settling each bucket once nothing later can change it."]
#![doc = r""]
#![doc = r" Matching rules are global passes: rule k reaches a day only after every earlier rule has"]
#![doc = r" reached every day whose matches could compete with it. A day settles once every rule has"]
#![doc = r" reached every day that could still claim its acquisitions, and loss deferral's window after"]
#![doc = r" it has passed."]

use std::collections::VecDeque;

use super::entry::{Bucket, Entry};
use super::{GainsLedger, LedgerError, SettledDisposal, Settlement};
use crate::{CostMethod, OpenLot, SelectionPolicy};

impl GainsLedger {
    pub(super) fn hold(&mut self, index: i64, entry: Entry) -> Result<(), LedgerError> {
        if self.buffer.back().is_none_or(|bucket| bucket.index < index) {
            let order = if self.pooled() {
                SelectionPolicy::AverageCost
            } else {
                self.policy.order()
            };
            let acquired = self.new_pool(order);
            self.buffer.push_back(Bucket {
                index,
                entries: VecDeque::new(),
                applied: 0,
                acquired,
            });
        }
        let matching = !self.policy.matching().is_empty();
        let bucket = self.buffer.back_mut().ok_or(LedgerError::OutOfOrder)?;
        if matching && let Entry::Acquired(acquisition) = &entry {
            bucket.acquired.add(OpenLot::try_new(
                acquisition.clone(),
                acquisition.quantity(),
            )?)?;
        }
        bucket.entries.push_back(entry);
        Ok(())
    }

    #[doc = r" Settles every bucket that the data through `complete` can no longer change, or every"]
    #[doc = r" bucket when `complete` is absent: provisional at the end of the data, final at a cutover,"]
    #[doc = r" whose later events belong to another policy."]
    pub(super) fn advance(
        &mut self,
        complete: Option<i64>,
        settlement: Settlement,
    ) -> Result<Vec<SettledDisposal>, LedgerError> {
        self.apply_ready_rules(complete)?;
        let mut settled = Vec::new();
        while let Some(front) = self.buffer.front() {
            if !self.settleable(front.index, complete) {
                break;
            }
            let Some(bucket) = self.buffer.pop_front() else {
                break;
            };
            if let CostMethod::PeriodicAverage(period) = self.policy.method() {
                settled.extend(self.settle_period(bucket, period, settlement)?);
            } else {
                settled.extend(self.settle_bucket(bucket, settlement)?);
            }
        }
        Ok(settled)
    }

    fn settle_bucket(
        &mut self,
        bucket: Bucket,
        settlement: Settlement,
    ) -> Result<Vec<SettledDisposal>, LedgerError> {
        let Bucket {
            mut entries,
            acquired,
            ..
        } = bucket;
        self.pool_same_day_proceeds(&mut entries)?;
        let matching = !self.policy.matching().is_empty();
        let mut settled = Vec::new();
        while let Some(entry) = entries.pop_front() {
            let entry = match (entry, matching) {
                (Entry::Acquired(acquisition), true) => {
                    let Some(lot) = acquired.get(acquisition.key()) else {
                        continue;
                    };
                    Entry::Acquired(acquisition.with_quantity_basis_and_loss_basis(
                        lot.remaining_quantity(),
                        lot.remaining_basis()?,
                        lot.remaining_loss_basis()?,
                    )?)
                }
                (entry, _) => entry,
            };
            settled.extend(self.process(entry, &mut entries, settlement)?);
        }
        Ok(settled)
    }

    fn settleable(&self, index: i64, complete: Option<i64>) -> bool {
        let after = self
            .policy
            .deferral()
            .map_or(0, |deferral| i64::from(deferral.days_after()));
        if complete.is_some_and(|complete| index.saturating_add(after) > complete) {
            return false;
        }
        self.policy
            .matching()
            .iter()
            .enumerate()
            .all(|(rule, matching)| {
                self.applied_through(
                    rule,
                    index.saturating_add(i64::from(matching.before())),
                    complete,
                )
            })
    }

    #[doc = r" Whether rule `rule` has reached every day through `day`, including days not yet seen."]
    fn applied_through(&self, rule: usize, day: i64, complete: Option<i64>) -> bool {
        complete.is_none_or(|complete| day <= complete)
            && self
                .buffer
                .iter()
                .take_while(|bucket| bucket.index <= day)
                .all(|bucket| bucket.applied > rule)
    }

    fn ready(&self, rule: usize, day: i64, complete: Option<i64>) -> bool {
        let rules = self.policy.matching();
        let Some(current) = rules.get(rule) else {
            return false;
        };
        let reach = day.saturating_add(i64::from(current.after()));
        complete.is_none_or(|complete| reach <= complete)
            && rules
                .iter()
                .take(rule)
                .enumerate()
                .all(|(earlier, matching)| {
                    self.applied_through(
                        earlier,
                        reach.saturating_add(i64::from(matching.before())),
                        complete,
                    )
                })
    }

    fn apply_ready_rules(&mut self, complete: Option<i64>) -> Result<(), LedgerError> {
        let rules = self.policy.matching().len();
        loop {
            let mut progressed = false;
            for rule in 0..rules {
                for position in 0..self.buffer.len() {
                    let Some(bucket) = self.buffer.get(position) else {
                        break;
                    };
                    if bucket.applied > rule {
                        continue;
                    }
                    if bucket.applied < rule || !self.ready(rule, bucket.index, complete) {
                        break;
                    }
                    self.apply_rule(rule, position)?;
                    if let Some(bucket) = self.buffer.get_mut(position) {
                        bucket.applied = bucket.applied.saturating_add(1);
                    }
                    progressed = true;
                }
            }
            if !progressed {
                return Ok(());
            }
        }
    }
}
