#![doc = "Bounded FIFO cache for hourly exchange-rate lookups during lot folds and gains replay."]

use std::collections::{HashMap, VecDeque};

use clams_rates::UtcHour;

use crate::rates::RateLookup;

#[doc = "Maximum hourly exchange-rate lookups held in memory by one fold or replay pass."]
const MAX_CACHED_RATES: usize = 4_096;

#[derive(Debug, Default)]
pub(in crate::lots) struct RateCache {
    entries: HashMap<UtcHour, RateLookup>,
    order: VecDeque<UtcHour>,
}

impl RateCache {
    pub(in crate::lots) fn new() -> Self {
        Self::default()
    }

    pub(in crate::lots) fn get_or_fetch<E>(
        &mut self,
        hour: UtcHour,
        fetch: impl FnOnce(UtcHour) -> Result<RateLookup, E>,
    ) -> Result<RateLookup, E> {
        if let Some(lookup) = self.entries.get(&hour) {
            return Ok(lookup.clone());
        }
        let lookup = fetch(hour)?;
        while self.entries.len() >= MAX_CACHED_RATES {
            let Some(evicted) = self.order.pop_front() else {
                break;
            };
            self.entries.remove(&evicted);
        }
        self.order.push_back(hour);
        self.entries.insert(hour, lookup.clone());
        Ok(lookup)
    }
}
