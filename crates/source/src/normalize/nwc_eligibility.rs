#![doc = "Eligibility of NWC payments for ingestion by direction and state."]
use serde::{Deserialize, Serialize};

#[doc = r" Maximum Bitcoin supply expressed in millisatoshis."]
pub const MAX_MONEY_MSAT: u64 = 2_100_000_000_000_000_000;

#[doc = r" Provider direction retained without assigning unsupported values economic meaning."]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "value")]
pub enum NwcPaymentDirection {
    #[doc = r" Incoming wallet record; an explicit zero fee gives exact receipt amounts."]
    Incoming,
    #[doc = r" Outgoing wallet record."]
    Outgoing,
    #[doc = r" Bounded extension-defined direction."]
    Unsupported(String),
}

#[doc = r" Provider lifecycle state retained without a locally invented rank."]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "value")]
pub enum NwcPaymentState {
    #[doc = r" Payment exists but is not settled."]
    Pending,
    #[doc = r" Funds are held before settlement."]
    Accepted,
    #[doc = r" Wallet reports final settlement."]
    Settled,
    #[doc = r" Outgoing attempt failed."]
    Failed,
    #[doc = r" Payment request expired."]
    Expired,
    #[doc = r" Payment or request was canceled."]
    Canceled,
    #[doc = r" Bounded extension-defined state."]
    Unsupported(String),
}

#[doc = r" Provider payment type retained without interpreting extensions."]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "value")]
pub enum NwcPaymentType {
    #[doc = r" NWC-09 BOLT11 payment semantics."]
    Bolt11,
    #[doc = r" Bounded extension-defined payment type."]
    Unsupported(String),
}

#[doc = r" A fixed reason an NWC payment observation cannot produce an exact journal."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NwcPaymentIssue {
    #[doc = r" Incoming NWC amount lacks exact recipient net/liquidity-fee semantics."]
    Incoming,
    #[doc = r" The provider direction is outside the reviewed profile."]
    UnsupportedDirection,
    #[doc = r" The payment is not in the final settled state."]
    NotSettled,
    #[doc = r" The provider state is outside the reviewed profile."]
    UnsupportedState,
    #[doc = r" The payment type is not BOLT11."]
    UnsupportedPaymentType,
    #[doc = r" Delivered principal is zero."]
    ZeroPrincipal,
    #[doc = r" Delivered principal exceeds Bitcoin's monetary bound."]
    PrincipalExceedsMaximum,
    #[doc = r" Paid fee is absent and cannot be treated as zero."]
    MissingFee,
    #[doc = r" Paid fee exceeds Bitcoin's monetary bound."]
    FeeExceedsMaximum,
    #[doc = r" Principal plus fee overflowed exact arithmetic."]
    GrossOverflow,
    #[doc = r" Principal plus fee exceeds Bitcoin's monetary bound."]
    GrossExceedsMaximum,
    #[doc = r" Native settlement time is absent."]
    MissingSettlementTime,
    #[doc = r" Native settlement time is zero or outside the supported Unix range."]
    InvalidSettlementTime,
    #[doc = r" Required BOLT11 payment-hash evidence is absent."]
    MissingPaymentHash,
}

#[doc = r" Deterministic journal eligibility for one NWC native payment record."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "status", content = "issues")]
pub enum NwcPaymentEligibility {
    #[doc = r" All exact direction-specific settlement requirements are present."]
    Eligible,
    #[doc = r" One or more ordered fixed review reasons prevent journalization."]
    NeedsReview(Vec<NwcPaymentIssue>),
}

pub(super) fn eligibility(
    direction: &NwcPaymentDirection,
    state: &NwcPaymentState,
    payment_type: &NwcPaymentType,
    amount: u64,
    fee: Option<u64>,
    settled_at: Option<u64>,
    payment_hash: Option<[u8; 32]>,
) -> NwcPaymentEligibility {
    let issues = [
        direction_issue(direction, fee),
        state_issue(state),
        (!matches!(payment_type, NwcPaymentType::Bolt11))
            .then_some(NwcPaymentIssue::UnsupportedPaymentType),
        principal_issue(amount),
        fee_issue(amount, fee),
        settlement_time_issue(settled_at),
        payment_hash
            .is_none()
            .then_some(NwcPaymentIssue::MissingPaymentHash),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    if issues.is_empty() {
        NwcPaymentEligibility::Eligible
    } else {
        NwcPaymentEligibility::NeedsReview(issues)
    }
}

const fn direction_issue(
    direction: &NwcPaymentDirection,
    fee: Option<u64>,
) -> Option<NwcPaymentIssue> {
    match direction {
        NwcPaymentDirection::Incoming if matches!(fee, Some(0)) => None,
        NwcPaymentDirection::Incoming => Some(NwcPaymentIssue::Incoming),
        NwcPaymentDirection::Outgoing => None,
        NwcPaymentDirection::Unsupported(_) => Some(NwcPaymentIssue::UnsupportedDirection),
    }
}

const fn state_issue(state: &NwcPaymentState) -> Option<NwcPaymentIssue> {
    match state {
        NwcPaymentState::Settled => None,
        NwcPaymentState::Unsupported(_) => Some(NwcPaymentIssue::UnsupportedState),
        NwcPaymentState::Pending
        | NwcPaymentState::Accepted
        | NwcPaymentState::Failed
        | NwcPaymentState::Expired
        | NwcPaymentState::Canceled => Some(NwcPaymentIssue::NotSettled),
    }
}

const fn principal_issue(amount: u64) -> Option<NwcPaymentIssue> {
    if amount == 0 {
        Some(NwcPaymentIssue::ZeroPrincipal)
    } else if amount > MAX_MONEY_MSAT {
        Some(NwcPaymentIssue::PrincipalExceedsMaximum)
    } else {
        None
    }
}

fn fee_issue(amount: u64, fee: Option<u64>) -> Option<NwcPaymentIssue> {
    match fee {
        None => Some(NwcPaymentIssue::MissingFee),
        Some(value) if value > MAX_MONEY_MSAT => Some(NwcPaymentIssue::FeeExceedsMaximum),
        Some(value) => match amount.checked_add(value) {
            None => Some(NwcPaymentIssue::GrossOverflow),
            Some(gross) if gross > MAX_MONEY_MSAT => Some(NwcPaymentIssue::GrossExceedsMaximum),
            Some(_) => None,
        },
    }
}

fn settlement_time_issue(settled_at: Option<u64>) -> Option<NwcPaymentIssue> {
    match settled_at {
        None => Some(NwcPaymentIssue::MissingSettlementTime),
        Some(0) => Some(NwcPaymentIssue::InvalidSettlementTime),
        Some(value) if i64::try_from(value).is_err() => {
            Some(NwcPaymentIssue::InvalidSettlementTime)
        }
        Some(_) => None,
    }
}
