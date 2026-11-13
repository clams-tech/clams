#![doc = r" Deadline arithmetic shared by HTTP requests."]
use std::time::{Duration, Instant};

use crate::Error;

#[doc = r" Combine the configured timeout with an optional caller deadline; the earlier wins."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`Error::Timeout`] when the configured deadline overflows."]
pub fn bounded_deadline(timeout: Duration, requested: Option<Instant>) -> Result<Instant, Error> {
    let configured = Instant::now().checked_add(timeout).ok_or(Error::Timeout)?;
    Ok(requested.map_or(configured, |deadline| deadline.min(configured)))
}

#[doc = r" Time left before `deadline`."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`Error::Timeout`] when no time is left."]
pub fn remaining(deadline: Instant) -> Result<Duration, Error> {
    let duration = deadline.saturating_duration_since(Instant::now());
    if duration.is_zero() {
        Err(Error::Timeout)
    } else {
        Ok(duration)
    }
}

#[doc = r" Fail when `deadline` has elapsed."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`Error::Timeout`] when no time is left."]
pub fn ensure_unexpired(deadline: Instant) -> Result<(), Error> {
    remaining(deadline).map(|_| ())
}
