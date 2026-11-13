#![doc = r" Wall-clock and monotonic time sources for the rates daemon."]
use std::{
    sync::Arc,
    time::{Instant, SystemTime, SystemTimeError, UNIX_EPOCH},
};

use clams_rates::{ModelError, UtcHour};

use crate::server::Clock;

#[doc = "Why the current hour could not be determined."]
#[derive(Debug, thiserror::Error)]
pub(crate) enum ClockError {
    #[doc = "The system clock is before 1970."]
    #[error("system clock is before the Unix epoch")]
    BeforeEpoch(#[from] SystemTimeError),
    #[doc = "The system clock does not fit the supported range."]
    #[error("system clock is out of range")]
    OutOfRange(#[from] std::num::TryFromIntError),
    #[doc = "The hour is outside the supported 2009 to 2100 range."]
    #[error(transparent)]
    Model(#[from] ModelError),
}

#[doc = "The current UTC hour from the system clock."]
pub(crate) fn wall_hour() -> Result<UtcHour, ClockError> {
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    Ok(UtcHour::floor_unix_seconds(i64::try_from(seconds)?)?)
}

#[doc = "Midnight UTC at or before `hour`: the archive cutoff for that moment."]
pub(crate) fn day_start(hour: UtcHour) -> Result<UtcHour, ModelError> {
    UtcHour::from_hours(hour.hours().div_euclid(24).saturating_mul(24))
}

#[doc = "A monotonic millisecond clock that starts at zero when created."]
pub(crate) fn monotonic() -> Clock {
    let start = Instant::now();
    Arc::new(move || u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX))
}
