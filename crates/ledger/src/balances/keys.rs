#![doc = r" Balance keys by account, asset and instrument."]

use crate::{AccountId, AssetId, ConnectionId, Instrument};

#[doc = r" The concrete account, asset, and instrument dimensions of a balance."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BalanceKey {
    pub(super) account: AccountId,
    pub(super) asset: AssetId,
    pub(super) instrument: Instrument,
}

impl BalanceKey {
    #[doc = r" Constructs a concrete balance key."]
    #[must_use]
    pub const fn new(account_id: AccountId, asset_id: AssetId, instrument: Instrument) -> Self {
        Self {
            account: account_id,
            asset: asset_id,
            instrument,
        }
    }

    #[doc = r" Returns the account identifier."]
    #[must_use]
    pub const fn account_id(self) -> AccountId {
        self.account
    }

    #[doc = r" Returns the asset identifier."]
    #[must_use]
    pub const fn asset_id(self) -> AssetId {
        self.asset
    }

    #[doc = r" Returns the instrument."]
    #[must_use]
    pub const fn instrument(self) -> Instrument {
        self.instrument
    }

    #[doc = r" Returns the connection that owns the instrument."]
    #[must_use]
    pub const fn connection_id(self) -> ConnectionId {
        self.instrument.connection_id()
    }
}

#[doc = r" An account and asset pair consolidated across connections."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AccountAssetKey {
    pub(super) account: AccountId,
    pub(super) asset: AssetId,
}

impl AccountAssetKey {
    #[doc = r" Constructs a consolidated account and asset key."]
    #[must_use]
    pub const fn new(account_id: AccountId, asset_id: AssetId) -> Self {
        Self {
            account: account_id,
            asset: asset_id,
        }
    }

    #[doc = r" Returns the account identifier."]
    #[must_use]
    pub const fn account_id(self) -> AccountId {
        self.account
    }

    #[doc = r" Returns the asset identifier."]
    #[must_use]
    pub const fn asset_id(self) -> AssetId {
        self.asset
    }
}
