#![doc = "The one built-in Bitcoin accounting identity shared by every source network."]

use clams_ledger::AssetId;
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::catalogue::AssetDefinition;

use crate::EngineRead;
use std::fmt;

#[doc = "The root is missing its automatically registered Bitcoin asset."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnregisteredBitcoinAsset;

impl fmt::Display for UnregisteredBitcoinAsset {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("the built-in Bitcoin asset is missing; create a new data root and reimport its sources")
    }
}

impl std::error::Error for UnregisteredBitcoinAsset {}

impl EngineRead<'_> {
    #[doc = "Returns the single native BTC identity, or None when it is unregistered."]
    #[doc = "Rejects invalid catalogue metadata; source networks do not change the identity."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns storage failures or invalid native Bitcoin metadata."]
    pub fn native_bitcoin_asset(&self) -> Result<Option<AssetId>, StorageError> {
        let Some(record) = self.asset_by_code(AssetDefinition::BITCOIN_CODE)? else {
            return Ok(None);
        };
        if !record.definition.is_native_bitcoin() {
            return Err(StorageError::InvalidInput(
                "registered BTC asset has invalid accounting metadata".to_owned(),
            ));
        }
        Ok(Some(record.definition.id))
    }
}

#[doc = "Resolves the single native BTC identity independently of source network."]
#[doc = "Missing or invalid catalogue metadata is an explicit error."]
pub(crate) fn registered_native_bitcoin_asset<E>(
    read: &EngineRead<'_>,
    storage: impl FnOnce(StorageError) -> E,
) -> Result<AssetId, E>
where
    E: From<UnregisteredBitcoinAsset>,
{
    read.native_bitcoin_asset()
        .map_err(storage)?
        .ok_or_else(|| UnregisteredBitcoinAsset.into())
}
