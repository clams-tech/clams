#![doc = "Pure txid-based matching between managed statement transfers and on-chain Bitcoin counterlegs."]

use std::collections::BTreeMap;

use clams_ledger::{AccountId, Amount, AssetId, ConnectionId, DateTime, EntrySide, Utc};

use super::{JournalLine, TransferTerms};

#[doc = "Prefix of journal `link_key` values that tag a statement transfer with its Bitcoin network and txid."]
pub const TXID_LINK_KEY_PREFIX: &[u8] = b"txid:";

#[doc = "Builds the canonical `journals.link_key` bytes for a `(network, txid)` statement transfer."]
#[must_use]
pub fn txid_link_key(network: &str, txid: &str) -> Vec<u8> {
    format!("txid:{network}:{txid}").into_bytes()
}

#[doc = "Parses a canonical `txid:{network}:{txid}` link key into `(network, txid)`."]
#[must_use]
pub fn parse_txid_link_key(key: &[u8]) -> Option<(&str, &str)> {
    let rest = key.strip_prefix(TXID_LINK_KEY_PREFIX)?;
    let Ok(text) = std::str::from_utf8(rest) else {
        return None;
    };
    let (network, txid) = text.split_once(':')?;
    if network.is_empty() || txid.len() != 64 {
        return None;
    }
    Some((network, txid))
}

#[doc = "One principal counterleg candidate sharing a `(network, txid)` correlation key."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TxidTransferCandidate {
    #[doc = "Journal and posting line identity of this counterleg."]
    pub line: JournalLine,
    #[doc = "Original accounting timestamp of the journal."]
    pub at: DateTime<Utc>,
    #[doc = "Original posting side (`Debit` for departure counterleg, `Credit` for arrival counterleg)."]
    pub side: EntrySide,
    #[doc = "Exact asset identity."]
    pub asset: AssetId,
    #[doc = "Exact positive principal amount and precision."]
    pub amount: Amount,
    #[doc = "Single owned custody paired with this counterleg."]
    pub custody: (ConnectionId, AccountId),
}

#[doc = "One uniquely matched statement-to-onchain transfer pair ordered from departure to arrival."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TxidTransferMatch {
    #[doc = "Departure counterleg (statement for withdrawal, on-chain for deposit)."]
    pub departure: JournalLine,
    #[doc = "Arrival counterleg (on-chain for withdrawal, statement for deposit)."]
    pub arrival: JournalLine,
    #[doc = "Resolved principal, clearing account, custodies and original source timestamps."]
    pub terms: TransferTerms,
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

#[doc = "Pairs statement and on-chain counterlegs sharing a `(network, txid)` when each `(direction, asset, amount)`"]
#[doc = "group has exactly one statement candidate and one opposite-side on-chain candidate with distinct custodies."]
#[must_use]
pub fn match_txid_transfers(
    statements: &[TxidTransferCandidate],
    onchain: &[TxidTransferCandidate],
    clearing: AccountId,
) -> Vec<TxidTransferMatch> {
    let mut statement_groups = BTreeMap::<MatchKey, Vec<&TxidTransferCandidate>>::new();
    for candidate in statements {
        if candidate.amount.value().is_zero() {
            continue;
        }
        statement_groups
            .entry(key_for(candidate.side, candidate.asset, candidate.amount))
            .or_default()
            .push(candidate);
    }
    let mut onchain_groups = BTreeMap::<MatchKey, Vec<&TxidTransferCandidate>>::new();
    for candidate in onchain {
        if candidate.amount.value().is_zero() {
            continue;
        }
        onchain_groups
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
        let Some(chain_group) = onchain_groups.get(&key) else {
            continue;
        };
        let [chain] = chain_group.as_slice() else {
            continue;
        };
        if stmt.custody == chain.custody {
            continue;
        }
        let (departure, arrival) = match stmt.side {
            EntrySide::Debit => (*stmt, *chain),
            EntrySide::Credit => (*chain, *stmt),
        };
        matches.push(TxidTransferMatch {
            departure: departure.line.clone(),
            arrival: arrival.line.clone(),
            terms: TransferTerms {
                asset: departure.asset,
                principal: departure.amount,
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
