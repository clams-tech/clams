#![doc = "Offline cached pairs, observed price pages and arithmetic means for UTC-day windows."]

use std::{num::NonZeroU32, ops::Range};

use clams_rates::{CurrencyPair, DailyAverage, ModelError, Rate, UtcHour, daily_averages};
use clams_storage_sqlite::api::Page;

use super::{RatesError, convert::rate_from_record};
use crate::EngineRead;

impl EngineRead<'_> {
    #[doc = "Lists the cached Bitcoin-to-fiat pairs in lexical order without fetching rates."]
    #[doc = "# Errors"]
    #[doc = "Returns unreadable stored pair or backend errors."]
    pub fn rate_pairs(&self) -> Result<Vec<CurrencyPair>, RatesError> {
        self.view()
            .rate_pairs()?
            .iter()
            .map(|pair| pair.parse().map_err(Into::into))
            .collect()
    }

    #[doc = "Reads observed rates in a half-open UTC-hour range, oldest first, after an exclusive continuation hour."]
    #[doc = "# Errors"]
    #[doc = "Rejects reversed ranges and cursors outside the range, and reports storage or rate-model failures."]
    pub fn rate_range(
        &self,
        pair: &CurrencyPair,
        range: Range<UtcHour>,
        after: Option<UtcHour>,
        limit: NonZeroU32,
    ) -> Result<Page<Rate, UtcHour>, RatesError> {
        let page = self.view().rate_range(
            &pair.to_string(),
            range.start.unix_seconds()..range.end.unix_seconds(),
            after.map(UtcHour::unix_seconds),
            limit,
        )?;
        Ok(Page {
            items: page
                .items
                .iter()
                .map(rate_from_record)
                .collect::<Result<_, _>>()?,
            next: page.next.map(UtcHour::from_unix_seconds).transpose()?,
        })
    }

    #[doc = "Reads arithmetic daily means in a window of at most the requested UTC calendar days."]
    #[doc = "The continuation is the inclusive start of the next window at UTC midnight. Missing days stay absent, so a window can return no means and still have a continuation. Partial boundary days use only observations inside the requested range."]
    #[doc = "# Errors"]
    #[doc = "Rejects reversed ranges and cursors outside the range, and reports storage or arithmetic failures."]
    pub fn daily_rate_range(
        &self,
        pair: &CurrencyPair,
        range: Range<UtcHour>,
        after: Option<UtcHour>,
        days: NonZeroU32,
    ) -> Result<Page<DailyAverage, UtcHour>, RatesError> {
        let from = after.unwrap_or(range.start);
        let end_hours = i64::from(days.get())
            .checked_mul(24)
            .and_then(|hours| hours.checked_sub(from.hours().rem_euclid(24)))
            .and_then(|hours| from.hours().checked_add(hours))
            .ok_or(ModelError::TimestampOutOfRange)?;
        let end = UtcHour::from_hours(end_hours.min(range.end.hours()))?;
        let hourly_after = after
            .filter(|hour| *hour != range.start)
            .map(|hour| {
                if range.contains(&hour) {
                    UtcHour::from_hours(
                        hour.hours()
                            .checked_sub(1)
                            .ok_or(ModelError::TimestampOutOfRange)?,
                    )
                } else {
                    Ok(hour)
                }
            })
            .transpose()?;
        let limit = days
            .get()
            .checked_mul(24)
            .and_then(NonZeroU32::new)
            .ok_or(ModelError::TimestampOutOfRange)?;
        let rates = self.rate_range(pair, range.start..end, hourly_after, limit)?;
        Ok(Page {
            items: daily_averages(&rates.items)?,
            next: (end < range.end).then_some(end),
        })
    }
}
