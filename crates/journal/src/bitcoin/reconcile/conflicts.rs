#![doc = "Conflict detection and single-value agreement across Bitcoin observations."]
use super::{
    BTreeMap, BTreeSet, Confirmation, Network, OutPoint, ResolvedBitcoinTransaction, Txid,
};

pub(super) fn one_value<T: Ord, E>(
    values: impl Iterator<Item = T>,
    empty: impl FnOnce() -> E,
    conflict: impl FnOnce(T, T) -> E,
) -> Result<T, E> {
    let values = values.collect::<BTreeSet<_>>();
    let mut values = values.into_iter();
    let Some(first) = values.next() else {
        return Err(empty());
    };
    if let Some(second) = values.next() {
        Err(conflict(first, second))
    } else {
        Ok(first)
    }
}
pub(super) fn optional_one_value<T: Ord, E>(
    values: impl Iterator<Item = T>,
    conflict: impl FnOnce(T, T) -> E,
) -> Result<Option<T>, E> {
    let values = values.collect::<BTreeSet<_>>();
    let mut values = values.into_iter();
    let first = values.next();
    let second = values.next();
    match (first, second) {
        (Some(first), Some(second)) => Err(conflict(first, second)),
        (first, None) => Ok(first),
        (None, Some(second)) => Ok(Some(second)),
    }
}
#[doc = r" One candidate spend retained in an outpoint conflict."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ConflictingSpend {
    pub(super) txid: Txid,
    pub(super) confirmation: Option<Confirmation>,
    pub(super) explicitly_rbf: bool,
}
impl ConflictingSpend {
    #[doc = r" Returns the spending transaction ID."]
    #[must_use]
    pub const fn txid(&self) -> Txid {
        self.txid
    }

    #[doc = r" Returns its active-chain confirmation assertion, if any."]
    #[must_use]
    pub const fn confirmation(&self) -> Option<Confirmation> {
        self.confirmation
    }

    #[doc = r" Returns whether the transaction explicitly signaled BIP125 RBF."]
    #[must_use]
    pub const fn explicitly_rbf(&self) -> bool {
        self.explicitly_rbf
    }
}
#[doc = r" Distinct transactions observed spending the same previous output."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpendConflict {
    pub(super) network: Network,
    pub(super) previous_output: OutPoint,
    pub(super) spends: Vec<ConflictingSpend>,
}
impl SpendConflict {
    #[doc = r" Returns the network on which the conflicting spends were observed."]
    #[must_use]
    pub const fn network(&self) -> Network {
        self.network
    }

    #[doc = r" Returns the multiply spent previous output."]
    #[must_use]
    pub const fn previous_output(&self) -> OutPoint {
        self.previous_output
    }

    #[doc = r" Returns candidate spends in canonical transaction-ID order."]
    #[must_use]
    pub fn spends(&self) -> &[ConflictingSpend] {
        &self.spends
    }

    #[doc = r" Returns whether incompatible active-chain confirmations were supplied."]
    #[must_use]
    pub fn has_multiple_confirmed_spends(&self) -> bool {
        self.spends
            .iter()
            .filter(|spend| spend.confirmation.is_some())
            .count()
            > 1
    }
}
#[doc = r" Finds transaction replacements or active-chain conflicts by shared outpoint."]
#[doc = r""]
#[doc = r" This function only reports objective conflicts. It does not choose a winner:"]
#[doc = r" explicit BIP125 signaling is neither necessary nor sufficient to prove which"]
#[doc = r" version is active, and confirmation assertions can be invalidated by reorgs."]
#[must_use]
pub fn detect_spend_conflicts(transactions: &[ResolvedBitcoinTransaction]) -> Vec<SpendConflict> {
    let mut by_outpoint = BTreeMap::<(Network, OutPoint), BTreeMap<Txid, ConflictingSpend>>::new();
    for transaction in transactions {
        for input in transaction.inputs() {
            by_outpoint
                .entry((transaction.network(), input.previous_output()))
                .or_default()
                .insert(
                    transaction.txid(),
                    ConflictingSpend {
                        txid: transaction.txid(),
                        confirmation: transaction.confirmation().copied(),
                        explicitly_rbf: transaction.provenance().explicitly_rbf(),
                    },
                );
        }
    }
    by_outpoint
        .into_iter()
        .filter_map(|((network, previous_output), spends)| {
            (spends.len() > 1).then(|| SpendConflict {
                network,
                previous_output,
                spends: spends.into_values().collect(),
            })
        })
        .collect()
}
