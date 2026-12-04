#![doc = r" Loss deferral: a loss is disallowed while replacement units are acquired around the disposal."]

use super::{MAX_WINDOW_DAYS, PolicyError};

#[doc = r" When replacement units must still be held to count."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ReplacementHeld {
    #[doc = r" Every unit acquired in the window that is still an open lot when the disposal settles."]
    Acquired,
    #[doc = r" As `Acquired`, further limited to the total holdings at the end of the window."]
    WindowEnd,
}

#[doc = r" Which holding period a replacement unit carries after taking a disallowed loss."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum HoldingPeriod {
    #[doc = r" The replacement keeps its own acquisition time."]
    Own,
    #[doc = r" The replacement's holding period also includes the replaced unit's: its acquisition"]
    #[doc = r" time moves earlier by the time the replaced unit was held."]
    Inherited,
}

#[doc = r" A loss is disallowed for the units replaced within the calendar-day window around a"]
#[doc = r" disposal and added to the basis of the replacing units, earliest acquisitions first. Under"]
#[doc = r" average cost the disposal's loss `L` is disallowed in the proportion `min(S, P, B) / S` of"]
#[doc = r" units disposed `S`, acquired in the window `P` and, when held at window end, held then `B`,"]
#[doc = r" and joins the cost of the pooled position instead of any acquisition."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct LossDeferral {
    days_before: u16,
    days_after: u16,
    held: ReplacementHeld,
    holding_period: HoldingPeriod,
}

impl LossDeferral {
    #[doc = r" Validates a window of calendar days before and after the disposal's day."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PolicyError::WindowTooLong`] above [`MAX_WINDOW_DAYS`] on either side."]
    pub const fn try_new(
        days_before: u16,
        days_after: u16,
        held: ReplacementHeld,
        holding_period: HoldingPeriod,
    ) -> Result<Self, PolicyError> {
        if days_before > MAX_WINDOW_DAYS || days_after > MAX_WINDOW_DAYS {
            return Err(PolicyError::WindowTooLong);
        }
        Ok(Self {
            days_before,
            days_after,
            held,
            holding_period,
        })
    }

    #[doc = r" Calendar days before the disposal's day in which acquisitions replace."]
    #[must_use]
    pub const fn days_before(&self) -> u16 {
        self.days_before
    }

    #[doc = r" Calendar days after the disposal's day in which acquisitions replace."]
    #[must_use]
    pub const fn days_after(&self) -> u16 {
        self.days_after
    }

    #[doc = r" Whether replacement units must still be held at the end of the window."]
    #[must_use]
    pub const fn held(&self) -> ReplacementHeld {
        self.held
    }

    #[doc = r" Whether a replacement inherits the replaced unit's holding period."]
    #[must_use]
    pub const fn holding_period(&self) -> HoldingPeriod {
        self.holding_period
    }
}
