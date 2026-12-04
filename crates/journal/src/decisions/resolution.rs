#![doc = "Resolves user-asserted transfer decisions against current source posting facts."]

use clams_ledger::{AccountId, Amount, AssetId, ConnectionId, EntrySide, PostingRole, Timestamp};

use super::{JournalLine, TransferDirection};

#[doc = "Maximum seconds a statement or managed endpoint may trail an on-chain endpoint (or vice versa) in a manual transfer link."]
pub const MAX_STATEMENT_ONCHAIN_SKEW_SECONDS: i64 = 24 * 60 * 60;

#[doc = "Source family of a transfer endpoint, used to bound cross-source timestamp skew."]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TransferEndpointKind {
    #[doc = "A Lightning or other endpoint requiring strict departure-at-or-before-arrival order."]
    #[default]
    Other,
    #[doc = "A statement or managed-balance endpoint whose provider timestamp can skew against block time."]
    Statement,
    #[doc = "A Bitcoin or Liquid on-chain transaction dated by block time."]
    Onchain,
}

#[doc = "Current source and user-decision facts for one selected transfer counterleg."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransferEndpointFacts {
    #[doc = "Effective account after explicit classification."]
    pub account_id: AccountId,
    #[doc = "Whether the effective account is a counterparty rather than an asset."]
    pub counterparty: bool,
    #[doc = "Distinct owned account and connection pairs on the opposite side of this asset."]
    pub custodies: Vec<(ConnectionId, AccountId)>,
    #[doc = "The journal's accounting time."]
    pub at: Timestamp,
    #[doc = "Retained source network, or absent for unscoped sources."]
    pub network: Option<String>,
    #[doc = "Original posting side."]
    pub side: EntrySide,
    #[doc = "Original asset identity."]
    pub asset: AssetId,
    #[doc = "Original exact amount and precision."]
    pub amount: Amount,
    #[doc = "Original ledger role distinguishing general postings and fees."]
    pub ledger_role: PostingRole,
    #[doc = "Whether the source event is excluded from reports."]
    pub excluded: bool,
    #[doc = "The selected counterleg's explicit account override, if present."]
    pub account_override: Option<AccountId>,
    #[doc = "Whether a source-native relation already uses this line."]
    pub native_relation: bool,
    #[doc = "Source family of this endpoint's journal."]
    pub kind: TransferEndpointKind,
}

#[doc = "Current asset, principal and clearing account for an eligible asserted pair."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TransferTerms {
    #[doc = "Current principal asset; no Bitcoin-specific units are assumed."]
    pub asset: AssetId,
    #[doc = "Equal positive principal in its original exact precision."]
    pub principal: Amount,
    #[doc = "Live account used for both effective counterlegs."]
    pub clearing_account: AccountId,
    #[doc = "The departure's single owned custody."]
    pub departure_custody: (ConnectionId, AccountId),
    #[doc = "The arrival's single owned custody."]
    pub arrival_custody: (ConnectionId, AccountId),
    #[doc = "Departure accounting time; equal-time endpoints are ordered departure first."]
    pub departure_at: Timestamp,
    #[doc = "Arrival accounting time."]
    pub arrival_at: Timestamp,
}

#[doc = "Why a retained transfer assertion cannot currently change accounting."]
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error, serde::Serialize)]
#[serde(tag = "kind", content = "direction", rename_all = "snake_case")]
pub enum TransferLinkInactive {
    #[doc = "A selected source journal or line is absent."]
    #[error("{0} endpoint is missing; choose a retained line")]
    MissingEndpoint(TransferDirection),
    #[doc = "A selected source event was excluded by the user."]
    #[error("{0} event is excluded; include it to activate this link")]
    ExcludedEndpoint(TransferDirection),
    #[doc = "The selected line is not an available principal counterleg."]
    #[error(
        "{0} line is not an available principal counterleg; choose a positive counterparty principal with the required side and no conflicting classification or source relation"
    )]
    NotPrincipalCounterleg(TransferDirection),
    #[doc = "The exact principal quantities or precisions differ."]
    #[error("transfer amounts differ; choose equal principal amounts and precision")]
    AmountMismatch,
    #[doc = "The asset or its source network differs."]
    #[error("transfer assets or networks differ; choose the same asset and network")]
    AssetMismatch,
    #[doc = "A journal has no single owned custody for its principal."]
    #[error("{0} journal has ambiguous owned custody; choose a journal with one owned custody")]
    AmbiguousCustody(TransferDirection),
    #[doc = "Both endpoints identify the same custody or line."]
    #[error("transfer endpoints have the same custody; choose distinct custodians")]
    SameCustody,
    #[doc = "The book lacks its internal transfer clearing account."]
    #[error(
        "InternalTransferClearing account is missing; restore the standard chart from a book backup before activating transfer links"
    )]
    MissingClearingAccount,
    #[doc = "Arrival precedes departure beyond the allowed cross-source skew."]
    #[error("transfer arrival precedes departure; choose a departure at or before arrival")]
    InvalidOrder,
}

#[doc = "The current eligibility of one retained transfer assertion."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TransferLinkStatus {
    #[doc = "Both source counterlegs satisfy the assertion and its live clearing account exists."]
    Active(TransferTerms),
    #[doc = "The assertion remains stored but has no accounting effect."]
    Inactive(TransferLinkInactive),
}

#[doc = "Resolves a correspondence from current endpoint facts without inferring ownership."]
#[doc = "Endpoint observations are ordered departure then arrival; a missing observation is explicit."]
#[doc = "Failures are prioritized by identity, missing, exclusion, override, native relation, fee,"]
#[doc = "source role, side, zero amount, asset, precision, amount, and clearing account."]
#[must_use]
pub fn resolve_transfer_link(
    from: &JournalLine,
    to: &JournalLine,
    endpoints: [Option<&TransferEndpointFacts>; 2],
    clearing: Option<AccountId>,
) -> TransferLinkStatus {
    use TransferDirection::{Arrival, Departure};
    use TransferLinkInactive as Inactive;
    if from == to {
        return TransferLinkStatus::Inactive(Inactive::SameCustody);
    }
    let (from, to) = match endpoints {
        [None, _] => return TransferLinkStatus::Inactive(Inactive::MissingEndpoint(Departure)),
        [Some(_), None] => return TransferLinkStatus::Inactive(Inactive::MissingEndpoint(Arrival)),
        [Some(from), Some(to)] => (from, to),
    };
    if let Some(reason) =
        conflict(from, to, clearing).or_else(|| invalid_endpoint(from, to, clearing))
    {
        return TransferLinkStatus::Inactive(reason);
    }
    match terms(from, to, clearing) {
        Ok(terms) => TransferLinkStatus::Active(terms),
        Err(reason) => TransferLinkStatus::Inactive(reason),
    }
}

fn terms(
    from: &TransferEndpointFacts,
    to: &TransferEndpointFacts,
    clearing: Option<AccountId>,
) -> Result<TransferTerms, TransferLinkInactive> {
    use TransferLinkInactive as Inactive;
    if from.asset != to.asset || from.network != to.network {
        return Err(Inactive::AssetMismatch);
    }
    if from.amount.precision() != to.amount.precision() || from.amount != to.amount {
        return Err(Inactive::AmountMismatch);
    }
    if from.at > to.at && !allowed_skew(from, to) {
        return Err(Inactive::InvalidOrder);
    }
    let [departure_custody] = from.custodies.as_slice() else {
        return Err(Inactive::AmbiguousCustody(TransferDirection::Departure));
    };
    let [arrival_custody] = to.custodies.as_slice() else {
        return Err(Inactive::AmbiguousCustody(TransferDirection::Arrival));
    };
    if departure_custody == arrival_custody {
        return Err(Inactive::SameCustody);
    }
    let clearing_account = clearing.ok_or(Inactive::MissingClearingAccount)?;
    Ok(TransferTerms {
        asset: from.asset,
        principal: from.amount,
        clearing_account,
        departure_custody: *departure_custody,
        arrival_custody: *arrival_custody,
        departure_at: from.at,
        arrival_at: to.at,
    })
}

fn allowed_skew(from: &TransferEndpointFacts, to: &TransferEndpointFacts) -> bool {
    let cross_chain = matches!(
        (from.kind, to.kind),
        (
            TransferEndpointKind::Statement,
            TransferEndpointKind::Onchain
        ) | (
            TransferEndpointKind::Onchain,
            TransferEndpointKind::Statement
        )
    );
    if !cross_chain {
        return false;
    }
    let Some(nanos) = from.at.signed_nanoseconds_since(to.at) else {
        return false;
    };
    let Some(max_nanos) = i128::from(MAX_STATEMENT_ONCHAIN_SKEW_SECONDS).checked_mul(1_000_000_000)
    else {
        return false;
    };
    nanos <= max_nanos
}

fn conflict(
    from: &TransferEndpointFacts,
    to: &TransferEndpointFacts,
    clearing: Option<AccountId>,
) -> Option<TransferLinkInactive> {
    use TransferDirection::{Arrival, Departure};
    use TransferLinkInactive as Inactive;
    for (direction, endpoint) in [(Departure, from), (Arrival, to)] {
        if endpoint.excluded {
            return Some(Inactive::ExcludedEndpoint(direction));
        }
    }
    for (direction, endpoint) in [(Departure, from), (Arrival, to)] {
        if endpoint.account_override.is_some() && endpoint.account_override != clearing {
            return Some(Inactive::NotPrincipalCounterleg(direction));
        }
    }
    None
}

fn invalid_endpoint(
    from: &TransferEndpointFacts,
    to: &TransferEndpointFacts,
    clearing: Option<AccountId>,
) -> Option<TransferLinkInactive> {
    use TransferDirection::{Arrival, Departure};
    use TransferLinkInactive as Inactive;
    for (direction, endpoint, expected) in [
        (Departure, from, EntrySide::Debit),
        (Arrival, to, EntrySide::Credit),
    ] {
        if endpoint.ledger_role == PostingRole::Fee
            || (endpoint.native_relation && Some(endpoint.account_id) == clearing)
            || (!endpoint.counterparty && Some(endpoint.account_id) != clearing)
            || endpoint.side != expected
            || endpoint.amount.value().is_zero()
        {
            return Some(Inactive::NotPrincipalCounterleg(direction));
        }
    }
    None
}
