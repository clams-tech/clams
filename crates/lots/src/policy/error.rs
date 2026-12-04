#![doc = r" Why a gains policy or designation was rejected."]

use thiserror::Error;

use super::MatchingRule;

#[doc = r" A gains policy combination, rule, window or designation that cannot apply."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PolicyError {
    #[doc = r" The same matching rule appears twice."]
    #[error("matching rule {} appears more than once; list each rule once", .0.as_text())]
    DuplicateRule(MatchingRule),
    #[doc = r" A day-count rule has no days."]
    #[error("a matching window needs at least one day; use same-day for the disposal's own day")]
    EmptyWindow,
    #[doc = r" A window exceeds the supported number of days."]
    #[error("matching and deferral windows are at most 366 days")]
    WindowTooLong,
    #[doc = r" Matching rules only precede a selection order."]
    #[error(
        "matching rules apply only before fifo, lifo, hifo, lofo or average-cost; remove the rules or choose one of those methods"
    )]
    MatchingWithMethod,
    #[doc = r" Matching rules match across the whole pool."]
    #[error("matching rules apply to the whole pool; use scope pool or remove the rules")]
    MatchingWithCustodyScope,
    #[doc = r" Matching rules and loss deferral both claim acquisitions around a disposal."]
    #[error(
        "matching rules and loss deferral both claim acquisitions around a disposal; choose one"
    )]
    MatchingWithDeferral,
    #[doc = r" Custody scope needs per-lot basis."]
    #[error(
        "custody scope needs a lot method (fifo, lifo, hifo, lofo, average-cost, specific-identification or tax-optimized)"
    )]
    CustodyScopeWithMethod,
    #[doc = r" Loss deferral adjusts the basis of individual lots or a pooled average."]
    #[error(
        "loss deferral needs a lot method (fifo, lifo, hifo, lofo, average-cost, specific-identification or tax-optimized)"
    )]
    DeferralWithMethod,
    #[doc = r" Average-cost loss deferral applies only over the whole pool."]
    #[error(
        "average-cost loss deferral applies to the whole pool; use scope pool or choose a lot method"
    )]
    AverageDeferralScope,
    #[doc = r" Average-cost loss deferral requires replacements to be held at the end of the window."]
    #[error(
        "average-cost loss deferral requires replacements held at the window end; pass replacement-held window-end"
    )]
    AverageDeferralHeld,
    #[doc = r" Portfolio-proportional method treats fee legs as non-cessions."]
    #[error(
        "portfolio-proportional treats Bitcoin fees as non-cessions; use fee-policy non-cession or choose another cost method"
    )]
    PortfolioFeePolicy,
    #[doc = r" A text form names no known choice."]
    #[error("unknown {kind} {value}; choose one of {choices}")]
    UnknownChoice {
        #[doc = r" What was being parsed."]
        kind: &'static str,
        #[doc = r" The rejected text."]
        value: String,
        #[doc = r" The accepted text forms."]
        choices: String,
    },
    #[doc = r" A matching rule's day count is not a whole number of days."]
    #[error("matching rule {value} needs a whole number of days such as days_after:30")]
    InvalidRuleDays {
        #[doc = r" The rejected text."]
        value: String,
        #[doc = r" Why the day count did not parse."]
        #[source]
        source: std::num::ParseIntError,
    },
    #[doc = r" A holding-period threshold is not BOUNDARY:LENGTH UNIT within the supported length."]
    #[error(
        "holding-period threshold {0} is invalid; use more-than: or at-least: and 1 to 1200 days, months or years, such as more-than:1y or at-least:12m"
    )]
    InvalidThreshold(String),
    #[doc = r" A designation names an identity that is not a valid lot identity."]
    #[error("lot designation names an invalid lot identity: {0}")]
    InvalidLotIdentity(#[source] crate::LotError),
    #[doc = r" Dated policies are not in strictly increasing time order."]
    #[error(
        "each dated gains policy must start after the one before it; give each --effective-from a distinct, later instant"
    )]
    CutoverOrder,
    #[doc = r" A designation is malformed."]
    #[error("invalid lot designation: {0}")]
    InvalidDesignation(&'static str),
}
