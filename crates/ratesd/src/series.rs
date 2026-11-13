#![doc = r" Validated hourly price series."]
use clams_rates::UtcHour;
use rust_decimal::Decimal;

#[doc = "A violated series invariant."]
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum SeriesError {
    #[doc = "Rows were not strictly ascending by hour."]
    #[error("series rows are not strictly ascending")]
    NotAscending,
    #[doc = "A value was zero or negative."]
    #[error("series value is not positive")]
    NotPositive,
}

#[doc = "Positive decimal values keyed by strictly ascending UTC hour."]
#[doc = ""]
#[doc = "The hour is the moment the value became known: the end of a candle for Bitstamp and the end"]
#[doc = "of the observation date for FRED. A value is therefore usable from its hour onward."]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Series {
    rows: Vec<(UtcHour, Decimal)>,
}

impl Series {
    #[doc = "Validate and wrap rows."]
    pub(crate) fn new(rows: Vec<(UtcHour, Decimal)>) -> Result<Self, SeriesError> {
        check(&rows, None)?;
        Ok(Self { rows })
    }

    #[doc = "All rows in ascending order."]
    pub(crate) fn rows(&self) -> &[(UtcHour, Decimal)] {
        &self.rows
    }

    #[doc = "The earliest hour, if any."]
    pub(crate) fn first_at(&self) -> Option<UtcHour> {
        self.rows.first().map(|(at, _)| *at)
    }

    #[doc = "The latest hour, if any."]
    pub(crate) fn last_at(&self) -> Option<UtcHour> {
        self.rows.last().map(|(at, _)| *at)
    }

    #[doc = "Append rows that must all be newer than the current last row."]
    pub(crate) fn append(&mut self, rows: Vec<(UtcHour, Decimal)>) -> Result<(), SeriesError> {
        check(&rows, self.last_at())?;
        self.rows.extend(rows);
        Ok(())
    }

    #[doc = "Append the rows strictly newer than the current last row, returning how many were new."]
    #[doc = ""]
    #[doc = "Upstream windows overlap the stored tail, and the first value seen for an hour is kept."]
    pub(crate) fn append_newer(
        &mut self,
        rows: Vec<(UtcHour, Decimal)>,
    ) -> Result<usize, SeriesError> {
        let last = self.last_at();
        let fresh: Vec<_> = rows
            .into_iter()
            .filter(|(at, _)| last.is_none_or(|last| *at > last))
            .collect();
        let added = fresh.len();
        self.append(fresh)?;
        Ok(added)
    }

    #[doc = "Rows with `from <= hour <= to`."]
    pub(crate) fn between(&self, from: UtcHour, to: UtcHour) -> &[(UtcHour, Decimal)] {
        let start = self.rows.partition_point(|(at, _)| *at < from);
        let end = self.rows.partition_point(|(at, _)| *at <= to);
        self.rows.get(start..end).unwrap_or_default()
    }

    #[doc = "The value at the latest hour not after `at`, if any."]
    pub(crate) fn at_or_before(&self, at: UtcHour) -> Option<Decimal> {
        let count = self.rows.partition_point(|(row_at, _)| *row_at <= at);
        let index = count.checked_sub(1)?;
        self.rows.get(index).map(|(_, value)| *value)
    }
}

fn check(rows: &[(UtcHour, Decimal)], after: Option<UtcHour>) -> Result<(), SeriesError> {
    if rows.iter().any(|(_, value)| *value <= Decimal::ZERO) {
        return Err(SeriesError::NotPositive);
    }
    let mut previous = after;
    for (at, _) in rows {
        if previous.is_some_and(|previous| *at <= previous) {
            return Err(SeriesError::NotAscending);
        }
        previous = Some(*at);
    }
    Ok(())
}
