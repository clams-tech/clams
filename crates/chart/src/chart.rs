#![doc = r" The chart of accounts, ancestry and owned-asset classification."]

use std::collections::{BTreeMap, BTreeSet};

use clams_ledger::AccountId;

use crate::{Account, AccountKind, AssetAccount, ChartError, SemanticKey, StandardAccount};

#[doc = r" Maximum number of parent edges from an account to its root."]
#[doc = r""]
#[doc = r" A root has depth zero, and a child of a root has depth one."]
pub const MAX_ACCOUNT_DEPTH: usize = 128;

#[doc = r" A complete, validated, deterministic chart of accounts snapshot."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChartOfAccounts {
    by_key: BTreeMap<SemanticKey, Account>,
    id_to_key: BTreeMap<AccountId, SemanticKey>,
}

impl ChartOfAccounts {
    pub(crate) fn from_standard(version: crate::StandardChartVersion) -> Self {
        match version {
            crate::StandardChartVersion::V1 => {
                let mut by_key = BTreeMap::new();
                let mut id_to_key = BTreeMap::new();
                for handle in crate::StandardAccount::ALL {
                    let account = handle.definition();
                    let key = account.key().clone();
                    id_to_key.insert(account.id(), key.clone());
                    by_key.insert(key, account);
                }
                Self { by_key, id_to_key }
            }
        }
    }

    #[doc = r" Validates account identities, keys, and the complete parent graph."]
    #[doc = r""]
    #[doc = r" Validation and resulting iteration order are independent of input order."]
    #[doc = r" The supplied collection may be empty."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`ChartError`] for duplicate IDs or keys, missing parents,"]
    #[doc = r" kind-inconsistent parent links, cycles, or excessive ancestry depth."]
    pub fn try_new(accounts: impl IntoIterator<Item = Account>) -> Result<Self, ChartError> {
        let mut accounts = accounts.into_iter().collect::<Vec<_>>();
        accounts.sort_by(|left, right| {
            left.id()
                .cmp(&right.id())
                .then_with(|| left.key().cmp(right.key()))
        });
        let mut by_id = BTreeMap::new();
        let mut by_key = BTreeMap::new();

        for account in accounts {
            let id = account.id();
            if by_id.contains_key(&id) {
                return Err(ChartError::DuplicateId { id });
            }
            let key = account.key().clone();
            if by_key.insert(key.clone(), id).is_some() {
                return Err(ChartError::DuplicateKey { key });
            }
            by_id.insert(id, account);
        }

        validate_direct_parent_links(&by_id)?;
        validate_ancestry(&by_id)?;

        let id_to_key = by_key.iter().map(|(key, id)| (*id, key.clone())).collect();
        let by_key = by_id
            .into_values()
            .map(|account| (account.key().clone(), account))
            .collect();

        Ok(Self { by_key, id_to_key })
    }

    #[doc = "Returns asset accounts outside technical clearing and third-party custody subtrees, which hold owned value."]
    #[must_use]
    pub fn owned_asset_accounts(&self) -> BTreeSet<AccountId> {
        let clearing = StandardAccount::Asset(AssetAccount::AssetClearing).id();
        let third_party = StandardAccount::Asset(AssetAccount::ThirdPartyCustody).id();
        self.accounts()
            .filter(|account| account.kind() == AccountKind::Asset)
            .filter(|account| {
                !self.is_descendant_or_self(account.id(), clearing)
                    && !self.is_descendant_or_self(account.id(), third_party)
            })
            .map(Account::id)
            .collect()
    }

    #[doc = "Reports whether `account_id` is `ancestor_id` or lies beneath it in this chart."]
    #[must_use]
    pub fn is_descendant_or_self(&self, account_id: AccountId, ancestor_id: AccountId) -> bool {
        self.path(account_id)
            .is_some_and(|path| path.iter().any(|ancestor| ancestor.id() == ancestor_id))
    }

    #[doc = r" Returns the number of accounts in the chart."]
    #[must_use]
    pub fn len(&self) -> usize {
        self.by_key.len()
    }

    #[doc = r" Returns whether the chart contains no accounts."]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_key.is_empty()
    }

    #[doc = r" Looks up an account by its ledger identifier."]
    #[must_use]
    pub fn get(&self, id: AccountId) -> Option<&Account> {
        let key = self.id_to_key.get(&id)?;
        self.by_key.get(key)
    }

    #[doc = r" Looks up an account by its validated semantic key."]
    #[must_use]
    pub fn get_by_key(&self, key: &SemanticKey) -> Option<&Account> {
        self.by_key.get(key)
    }

    #[doc = r" Iterates over all accounts in ascending semantic-key order."]
    pub fn accounts(&self) -> impl ExactSizeIterator<Item = &Account> {
        self.by_key.values()
    }

    #[doc = r" Iterates over root accounts in ascending semantic-key order."]
    pub fn roots(&self) -> impl Iterator<Item = &Account> {
        self.accounts()
            .filter(|account| account.parent_id().is_none())
    }

    #[doc = r" Iterates over the direct children of `parent_id` in semantic-key order."]
    #[doc = r""]
    #[doc = r" An unknown parent produces an empty iterator."]
    pub fn children_of(&self, parent_id: AccountId) -> impl Iterator<Item = &Account> {
        self.accounts()
            .filter(move |account| account.parent_id() == Some(parent_id))
    }

    #[doc = r" Returns an account's path from its root through the account itself."]
    #[doc = r""]
    #[doc = r" Returns `None` when `account_id` is not in the chart. The path is always"]
    #[doc = r" nonempty for a present account because construction has already validated"]
    #[doc = r" every parent link."]
    #[must_use]
    pub fn path(&self, account_id: AccountId) -> Option<Vec<&Account>> {
        let mut path = Vec::new();
        let mut cursor = self.get(account_id)?;
        loop {
            path.push(cursor);
            let Some(parent_id) = cursor.parent_id() else {
                break;
            };
            cursor = self.get(parent_id)?;
        }
        path.reverse();
        Some(path)
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for ChartOfAccounts {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let accounts: Vec<&Account> = self.accounts().collect();
        accounts.serialize(serializer)
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for ChartOfAccounts {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let accounts = Vec::<Account>::deserialize(deserializer)?;
        Self::try_new(accounts).map_err(serde::de::Error::custom)
    }
}

fn validate_direct_parent_links(accounts: &BTreeMap<AccountId, Account>) -> Result<(), ChartError> {
    for account in accounts.values() {
        let Some(parent_id) = account.parent_id() else {
            continue;
        };
        let parent = accounts.get(&parent_id).ok_or(ChartError::MissingParent {
            account_id: account.id(),
            parent_id,
        })?;
        if account.kind() != parent.kind() {
            return Err(ChartError::KindMismatch {
                account_id: account.id(),
                account_kind: account.kind(),
                parent_id,
                parent_kind: parent.kind(),
            });
        }
    }
    Ok(())
}

fn validate_ancestry(accounts: &BTreeMap<AccountId, Account>) -> Result<(), ChartError> {
    for start in accounts.values() {
        let mut visited = BTreeSet::new();
        let mut cursor = start;
        let mut depth = 0_usize;

        loop {
            if !visited.insert(cursor.id()) {
                return Err(ChartError::Cycle {
                    account_id: cursor.id(),
                });
            }
            let Some(parent_id) = cursor.parent_id() else {
                break;
            };
            depth = depth.saturating_add(1);
            if depth > MAX_ACCOUNT_DEPTH {
                return Err(ChartError::DepthExceeded {
                    account_id: start.id(),
                    depth,
                    max_depth: MAX_ACCOUNT_DEPTH,
                });
            }
            cursor = accounts.get(&parent_id).ok_or(ChartError::MissingParent {
                account_id: cursor.id(),
                parent_id,
            })?;
        }
    }
    Ok(())
}

