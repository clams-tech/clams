#![doc = "Liquid descriptor ownership and explicit provider binding for mapped statements."]

use clams_storage_sqlite::api::{
    ConnectionKind, ConnectionState,
    catalogue::{AssetDefinition, ConnectionSettings, LiquidDescriptorConnectionConfiguration},
};

use super::{LiquidCsvError, LiquidCsvRequest};
use crate::{
    EngineRead,
    connections::onchain_source::{ResolvedOnchainSource, resolve_onchain_source},
};
use clams_storage_sqlite::api::catalogue::OnchainChain;

pub(super) struct Wallet {
    pub(super) settings: LiquidDescriptorConnectionConfiguration,
    pub(super) first: bool,
    pub(super) source: Option<ResolvedOnchainSource>,
}

impl Wallet {
    pub(super) fn resolve(
        read: &EngineRead<'_>,
        request: &LiquidCsvRequest<'_>,
    ) -> Result<Self, LiquidCsvError> {
        let wallet =
            read.connection_descriptor(request.connection_id)?
                .ok_or(LiquidCsvError::Invalid(
                    "Liquid CSV connection is not registered",
                ))?;
        if wallet.connection.kind != ConnectionKind::LiquidDescriptor
            || wallet.connection.state != ConnectionState::Active
        {
            return Err(LiquidCsvError::Invalid(
                "Liquid CSV requires an active Liquid descriptor connection",
            ));
        }
        let Some(ConnectionSettings::LiquidDescriptor(settings)) = wallet
            .configuration
            .and_then(|record| record.configuration.settings)
        else {
            return Err(LiquidCsvError::Invalid(
                "configure the Liquid descriptor connection before importing CSV",
            ));
        };
        let stored = read.liquid_csv_genesis(request.connection_id)?;
        if stored.is_some_and(|genesis| genesis != request.network) {
            return Err(LiquidCsvError::Invalid(
                "Liquid CSV genesis differs from the registered wallet's network",
            ));
        }
        let source = request
            .hydrate
            .map(|id| {
                if id != settings.source_id {
                    return Err(LiquidCsvError::Invalid(
                        "select the Liquid provider registered for this wallet",
                    ));
                }
                let source = resolve_onchain_source(read, id)?;
                source
                    .require_chain(OnchainChain::Liquid)
                    .map_err(LiquidCsvError::hydrate)?;
                Ok(source)
            })
            .transpose()?;
        Ok(Self {
            settings: *settings,
            first: stored.is_none(),
            source,
        })
    }

    pub(super) fn policy_asset(
        &self,
        network: elements::BlockHash,
    ) -> Result<Option<AssetDefinition>, LiquidCsvError> {
        if !self.first {
            return Ok(None);
        }
        let reference = self.settings.policy_asset_reference(&network).ok_or(
            LiquidCsvError::Invalid(
                "configure the native Liquid policy asset for this genesis before importing CSV",
            ),
        )?;
        let id = clams_ledger::AssetId::try_from_bytes(uuid::Uuid::new_v4().into_bytes())
            .map_err(LiquidCsvError::hydrate)?;
        Ok(Some(AssetDefinition::liquid_bitcoin(id, reference)?))
    }
}
