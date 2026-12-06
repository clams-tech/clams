#![doc = "Pure txid- and payment-hash-keyed matching between managed statement transfers and owned on-chain or Lightning counterlegs."]

use std::collections::BTreeMap;

use clams_ledger::{AccountId, Amount, AssetId, ConnectionId, EntrySide, Timestamp};

use super::{JournalLine, TransferTerms};

const TXID_PREFIX: &str = "txid:";
const PAYMENT_HASH_PREFIX: &str = "payment-hash:";

#[doc = "The settlement identity a statement transfer's `journals.link_key` names, with its Bitcoin network."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TransferLinkKey<'a> {
    #[doc = "A canonical lowercase Bitcoin transaction id; the counterleg is the owned on-chain transaction."]
    Txid {
        #[doc = "Bitcoin network name."]
        network: &'a str,
        #[doc = "Canonical lowercase 64-hex transaction id."]
        txid: &'a str,
    },
    #[doc = "A canonical lowercase Lightning payment hash; the counterleg is the owned Lightning settlement."]
    PaymentHash {
        #[doc = "Bitcoin network name."]
        network: &'a str,
        #[doc = "Canonical lowercase 64-hex payment hash."]
        hash: &'a str,
    },
}

impl<'a> TransferLinkKey<'a> {
    #[doc = "Parses a canonical `txid:{network}:{txid}` or `payment-hash:{network}:{hash}` link key."]
    #[must_use]
    pub fn parse(key: &'a [u8]) -> Option<Self> {
        let Ok(text) = std::str::from_utf8(key) else {
            return None;
        };
        if let Some((network, txid)) = network_and_hex(text, TXID_PREFIX) {
            return Some(Self::Txid { network, txid });
        }
        let (network, hash) = network_and_hex(text, PAYMENT_HASH_PREFIX)?;
        Some(Self::PaymentHash { network, hash })
    }

    #[doc = "Builds the canonical `journals.link_key` bytes of this settlement identity."]
    #[must_use]
    pub fn to_bytes(self) -> Vec<u8> {
        match self {
            Self::Txid { network, txid } => format!("{TXID_PREFIX}{network}:{txid}"),
            Self::PaymentHash { network, hash } => {
                format!("{PAYMENT_HASH_PREFIX}{network}:{hash}")
            }
        }
        .into_bytes()
    }

    #[doc = "The Bitcoin network both counterlegs settle on."]
    #[must_use]
    pub const fn network(self) -> &'a str {
        match self {
            Self::Txid { network, .. } | Self::PaymentHash { network, .. } => network,
        }
    }
}

#[doc = "One principal counterleg candidate sharing a [`TransferLinkKey`]."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LinkedTransferCandidate {
    #[doc = "Journal and posting line identity of this counterleg."]
    pub line: JournalLine,
    #[doc = "Original accounting timestamp of the journal."]
    pub at: Timestamp,
    #[doc = "Original posting side (`Debit` for departure counterleg, `Credit` for arrival counterleg)."]
    pub side: EntrySide,
    #[doc = "Exact asset identity."]
    pub asset: AssetId,
    #[doc = "Exact positive principal amount and precision."]
    pub amount: Amount,
    #[doc = "Single owned custody paired with this counterleg."]
    pub custody: (ConnectionId, AccountId),
}

#[doc = "One uniquely matched statement-to-counterleg transfer pair ordered from departure to arrival."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LinkedTransferMatch {
    #[doc = "Departure counterleg (statement for withdrawal, on-chain or Lightning for deposit)."]
    pub departure: JournalLine,
    #[doc = "Arrival counterleg (on-chain or Lightning for withdrawal, statement for deposit)."]
    pub arrival: JournalLine,
    #[doc = "Resolved principal, clearing account, custodies and original source timestamps."]
    pub terms: TransferTerms,
}

fn network_and_hex<'a>(text: &'a str, prefix: &str) -> Option<(&'a str, &'a str)> {
    let (network, value) = text.strip_prefix(prefix)?.split_once(':')?;
    (!network.is_empty() && value.len() == 64).then_some((network, value))
}

type MatchKey = (u8, AssetId, u8, i128);

fn side_code(side: EntrySide) -> u8 {
    match side {
        EntrySide::Debit => 0,
        EntrySide::Credit => 1,
    }
}

fn opposite_side(side: EntrySide) -> EntrySide {
    match side {
        EntrySide::Debit => EntrySide::Credit,
        EntrySide::Credit => EntrySide::Debit,
    }
}

fn key_for(side: EntrySide, asset: AssetId, amount: Amount) -> MatchKey {
    (
        side_code(side),
        asset,
        amount.precision(),
        amount.value().mantissa(),
    )
}

#[doc = "Pairs statement and settlement counterlegs sharing one [`TransferLinkKey`] when each `(direction, asset, amount)`"]
#[doc = "group has exactly one statement candidate and one opposite-side settlement candidate with distinct custodies."]
#[must_use]
pub fn match_linked_transfers(
    statements: &[LinkedTransferCandidate],
    settlements: &[LinkedTransferCandidate],
    clearing: AccountId,
) -> Vec<LinkedTransferMatch> {
    let mut statement_groups = BTreeMap::<MatchKey, Vec<&LinkedTransferCandidate>>::new();
    for candidate in statements {
        if candidate.amount.value().is_zero() {
            continue;
        }
        statement_groups
            .entry(key_for(candidate.side, candidate.asset, candidate.amount))
            .or_default()
            .push(candidate);
    }
    let mut settlement_groups = BTreeMap::<MatchKey, Vec<&LinkedTransferCandidate>>::new();
    for candidate in settlements {
        if candidate.amount.value().is_zero() {
            continue;
        }
        settlement_groups
            .entry(key_for(
                opposite_side(candidate.side),
                candidate.asset,
                candidate.amount,
            ))
            .or_default()
            .push(candidate);
    }
    let mut matches = Vec::new();
    for (key, stmt_group) in statement_groups {
        let [stmt] = stmt_group.as_slice() else {
            continue;
        };
        let Some(settlement_group) = settlement_groups.get(&key) else {
            continue;
        };
        let [settlement] = settlement_group.as_slice() else {
            continue;
        };
        if stmt.custody == settlement.custody {
            continue;
        }
        let (departure, arrival) = match stmt.side {
            EntrySide::Debit => (*stmt, *settlement),
            EntrySide::Credit => (*settlement, *stmt),
        };
        let Ok(zero_fee) = clams_ledger::Amount::zero(departure.amount.precision()) else {
            continue;
        };
        matches.push(LinkedTransferMatch {
            departure: departure.line.clone(),
            arrival: arrival.line.clone(),
            terms: TransferTerms {
                asset: departure.asset,
                arrival_asset: arrival.asset,
                principal: departure.amount,
                fee: zero_fee,
                clearing_account: clearing,
                departure_custody: departure.custody,
                arrival_custody: arrival.custody,
                departure_at: departure.at,
                arrival_at: arrival.at,
            },
        });
    }
    matches
}
