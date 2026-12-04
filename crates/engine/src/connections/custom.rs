#![doc = "Custom connection settings: the saved statement mapping and the fiat quote assets it registers."]

use clams_ledger::AssetId;
use clams_rates::FiatCode;
use clams_source::csv_mapping::{StatementMapping, decode_statement_mapping};
use clams_storage_sqlite::api::catalogue::{
    AssetClass, AssetDefinition, CatalogueChangeSet, CatalogueMutation, ConnectionSettings,
    CustomConnectionConfiguration,
};
use uuid::Uuid;

use super::{
    ConnectionSetupError,
    configuring::{ConfigurePlan, Configuring},
};
use crate::{Engine, EngineRead};

#[doc = "The currency a River statement quotes its trades in."]
const RIVER_QUOTE: &str = "USD";

impl Engine {
    #[doc = "Validates a Custom connection's mapping for `target` and plans saving it, registering"]
    #[doc = "each quote currency the mapping names that the book lacks and the rates service supports."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects an undecodable mapping, an onchain or Liquid mapping, which imports into its"]
    #[doc = "wallet connection, and a quote currency that is neither registered compatibly nor a"]
    #[doc = "supported fiat currency."]
    pub(crate) fn plan_custom(
        &self,
        target: Configuring<'_>,
        settings: &CustomConnectionConfiguration,
    ) -> Result<ConfigurePlan, ConnectionSetupError> {
        settings
            .check()
            .map_err(|reason| ConnectionSetupError::CustomMapping(reason.to_string()))?;
        let mapping = decode_statement_mapping(settings.mapping.as_bytes())
            .map_err(|error| ConnectionSetupError::CustomMapping(error.to_string()))?;
        let read = self.read()?;
        let descriptor = target
            .descriptor(&read)?
            .ok_or(ConnectionSetupError::MissingConnection(target.id()))?;
        let configuration = descriptor
            .configuration
            .map(|record| record.configuration)
            .ok_or(ConnectionSetupError::MissingConnection(target.id()))?;
        let mut changes = Vec::new();
        for quote in quotes(&mapping)? {
            if let Some(definition) = quote_registration(&read, &mapping, &quote)? {
                changes.push(CatalogueMutation::PutAsset { definition });
            }
        }
        let mut updated = configuration;
        updated.settings = Some(ConnectionSettings::Custom(settings.clone()));
        changes.push(CatalogueMutation::PutConnectionConfiguration {
            configuration: updated,
        });
        Ok(ConfigurePlan {
            changes: CatalogueChangeSet { changes },
            material: None,
        })
    }
}

#[doc = "The quote currency codes and precisions `mapping` binds at import."]
fn quotes(mapping: &StatementMapping) -> Result<Vec<(String, u8)>, ConnectionSetupError> {
    match mapping {
        StatementMapping::Custom(custom) => Ok(custom
            .declared_quote_assets()
            .iter()
            .map(|quote| (quote.code.clone(), quote.precision))
            .collect()),
        StatementMapping::River(_) => Ok(vec![(RIVER_QUOTE.to_owned(), 2)]),
        StatementMapping::Phoenix(_) | StatementMapping::Lightning(_) => Ok(Vec::new()),
        StatementMapping::Onchain(_) => Err(ConnectionSetupError::WalletMapping {
            format: "onchain",
            wallet: "Address, xpub or descriptor",
        }),
        StatementMapping::Liquid(_) => Err(ConnectionSetupError::WalletMapping {
            format: "liquid",
            wallet: "Liquid descriptor",
        }),
    }
}

#[doc = "The USD fiat asset a new River connection registers, or `None` when the book already has"]
#[doc = "an asset coded USD; an incompatible one keeps River trades for review at import."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Returns storage errors and a rejected generated identity."]
pub(super) fn missing_river_usd(
    read: &EngineRead<'_>,
) -> Result<Option<AssetDefinition>, clams_storage_sqlite::api::StorageError> {
    if read.asset_by_code(RIVER_QUOTE)?.is_some() {
        return Ok(None);
    }
    let id = AssetId::try_from_bytes(Uuid::new_v4().into_bytes()).map_err(|error| {
        clams_storage_sqlite::api::StorageError::InvalidInput(error.to_string())
    })?;
    Ok(Some(AssetDefinition::reporting_fiat(id, RIVER_QUOTE)?))
}

#[doc = "The fiat asset to register for `quote`, or `None` when the book already holds a"]
#[doc = "compatible one."]
fn quote_registration(
    read: &EngineRead<'_>,
    mapping: &StatementMapping,
    (code, precision): &(String, u8),
) -> Result<Option<AssetDefinition>, ConnectionSetupError> {
    let accepts = |candidate: u8| match mapping {
        StatementMapping::Custom(custom) => custom.accepts_quote_asset_precision(code, candidate),
        StatementMapping::River(_)
        | StatementMapping::Phoenix(_)
        | StatementMapping::Lightning(_)
        | StatementMapping::Onchain(_)
        | StatementMapping::Liquid(_) => candidate == *precision,
    };
    let missing = || ConnectionSetupError::QuoteAsset {
        code: code.clone(),
        precision: *precision,
    };
    if let Some(asset) = read.asset_by_code(code)? {
        let asset = asset.definition;
        let compatible = matches!(asset.class, AssetClass::Fiat | AssetClass::Stablecoin)
            && asset.unit.as_str() == code
            && accepts(asset.precision);
        return if compatible { Ok(None) } else { Err(missing()) };
    }
    if FiatCode::parse(code).is_err() || !accepts(2) {
        return Err(missing());
    }
    let id = AssetId::try_from_bytes(Uuid::new_v4().into_bytes()).map_err(|error| {
        clams_storage_sqlite::api::StorageError::InvalidInput(error.to_string())
    })?;
    Ok(Some(AssetDefinition::reporting_fiat(id, code)?))
}
