#![doc = "Setting and reading a connection's single accounting policy."]

use clams_ledger::ConnectionId;
use clams_ledger::Revision;
use clams_storage_sqlite::api::connection_policy::{
    ConnectionPolicy, LiquidPolicy, StoredConnectionPolicy,
};
use clams_storage_sqlite::api::{ConnectionKind, StorageError};

use crate::{Engine, EngineRead, connections::bitcoin_policy, nwc_receipt_policy};

pub(crate) mod accounts;

impl Engine {
    #[doc = "Validates `policy` for `connection_id` without writing and returns the current revision (zero when unset) and whether applying it would change stored policy."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects an unregistered connection, a section that does not fit the connection kind, any"]
    #[doc = "malformed or duplicate assertion (the message names the part), and storage failures."]
    pub fn preview_connection_policy(
        &self,
        connection_id: ConnectionId,
        policy: &ConnectionPolicy,
    ) -> Result<(Revision, bool), StorageError> {
        let read = self.read()?;
        validate_for_write(&read, connection_id, policy)?;
        let stored = read.connection_policy(connection_id)?;
        let revision = stored
            .as_ref()
            .map_or(Revision(0), |record| record.revision);
        let would_change = stored
            .as_ref()
            .is_none_or(|record| record.policy != *policy);
        Ok((revision, would_change))
    }

    #[doc = "Stores `policy` as the whole policy of `connection_id` and returns its revision and whether it changed."]
    #[doc = ""]
    #[doc = "A policy equal to the stored one writes nothing and returns the stored revision."]
    #[doc = "A section is accepted only for the connection kind it applies to: `nwc_receipts` for NWC,"]
    #[doc = "`bitcoin` for Address, xpub and descriptor wallets, `liquid` for Liquid descriptors, and"]
    #[doc = "`unknown_counterparties` for every kind, whose accounts must be active chart accounts"]
    #[doc = "of the income (receipts) or expense (sends) kind. The"]
    #[doc = "next `journals process` rebuilds journal-affecting choices; report-only profitability choices apply immediately."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects an unregistered connection, a section that does not fit the connection kind, any"]
    #[doc = "malformed or duplicate assertion (the message names the part), and storage failures."]
    pub fn set_connection_policy(
        &mut self,
        connection_id: ConnectionId,
        policy: &ConnectionPolicy,
    ) -> Result<(Revision, bool), StorageError> {
        let read = self.read()?;
        validate_for_write(&read, connection_id, policy)?;
        drop(read);
        self.store.set_connection_policy(connection_id, policy)
    }
}

fn validate_for_write(
    read: &EngineRead<'_>,
    connection_id: ConnectionId,
    policy: &ConnectionPolicy,
) -> Result<(), StorageError> {
    let descriptor = read.connection_descriptor(connection_id)?.ok_or_else(|| {
        invalid("connection is not registered; register it before setting a policy")
    })?;
    validate(connection_id, descriptor.connection.kind, policy)?;
    if let Some(accounts) = &policy.unknown_counterparties {
        accounts::validate(&crate::chart_edit::read_chart(read)?, accounts)?;
    }
    if let Some(liquid) = &policy.liquid
        && let Some(clams_storage_sqlite::api::catalogue::ConnectionSettings::LiquidDescriptor(_)) =
            descriptor
                .configuration
                .as_ref()
                .and_then(|record| record.configuration.settings.as_ref())
    {
        let genesis = read.view().liquid_genesis(connection_id)?;
        validate_peg_endpoints(
            read,
            genesis.map(|genesis| genesis.to_string()).as_deref(),
            liquid,
        )?;
    }
    Ok(())
}

impl EngineRead<'_> {
    #[doc = "Reads a connection's policy and revision, or `None` when no policy was ever set."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Reports corruption when the stored record cannot be decoded."]
    pub fn connection_policy(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<StoredConnectionPolicy>, StorageError> {
        self.view().connection_policy(connection_id)
    }
}

fn validate(
    connection_id: ConnectionId,
    kind: ConnectionKind,
    policy: &ConnectionPolicy,
) -> Result<(), StorageError> {
    require_kind(
        "lightning_profitability",
        policy.lightning_profitability.is_some(),
        matches!(
            kind,
            ConnectionKind::CoreLn
                | ConnectionKind::Lnd
                | ConnectionKind::Nwc
                | ConnectionKind::Phoenixd
        ),
    )?;
    if let Some(profitability) = &policy.lightning_profitability {
        profitability
            .validate()
            .map_err(StorageError::InvalidInput)?;
    }
    require_kind(
        "nwc_receipts",
        !policy.nwc_receipts.is_empty(),
        kind == ConnectionKind::Nwc,
    )?;
    require_kind(
        "bitcoin",
        policy.bitcoin.is_some(),
        bitcoin_policy_supported(kind),
    )?;
    require_kind(
        "liquid",
        policy.liquid.is_some(),
        kind == ConnectionKind::LiquidDescriptor,
    )?;
    nwc_receipt_policy::validate_entries(&policy.nwc_receipts)
        .map_err(StorageError::InvalidInput)?;
    if let Some(bitcoin) = &policy.bitcoin {
        bitcoin_policy::validate(connection_id, bitcoin).map_err(StorageError::InvalidInput)?;
    }
    if let Some(liquid) = &policy.liquid {
        validate_liquid(liquid)?;
    }
    Ok(())
}

fn require_kind(section: &str, present: bool, fits: bool) -> Result<(), StorageError> {
    if present && !fits {
        return Err(invalid(&format!(
            "the `{section}` policy section does not apply to this connection kind; remove it"
        )));
    }
    Ok(())
}

fn validate_liquid(liquid: &LiquidPolicy) -> Result<(), StorageError> {
    let mut identities = std::collections::BTreeSet::new();
    for binding in &liquid.asset_bindings {
        let network: elements::BlockHash =
            binding
                .network
                .parse()
                .map_err(StorageError::invalid_because(
                    "Liquid asset mapping network is invalid",
                ))?;
        let asset: elements::AssetId =
            binding
                .liquid_asset
                .parse()
                .map_err(StorageError::invalid_because(
                    "Liquid native asset mapping is invalid",
                ))?;
        let ledger = binding
            .ledger_asset
            .parse::<clams_ledger::AssetId>()
            .map_err(StorageError::invalid_because(
                "Liquid ledger asset mapping is invalid",
            ))?;
        if binding.network != network.to_string()
            || binding.liquid_asset != asset.to_string()
            || binding.ledger_asset != ledger.to_string()
        {
            return Err(invalid(
                "Liquid asset mappings must use canonical lower-case identities",
            ));
        }
        if !identities.insert((network, asset)) {
            return Err(invalid("Liquid asset mapping repeats a native asset"));
        }
    }
    let mut endpoints = std::collections::BTreeSet::new();
    let mut outputs = std::collections::BTreeSet::new();
    for peg in &liquid.pegs {
        if !endpoints.insert((&peg.liquid_txid, peg.endpoint)) {
            return Err(invalid("Liquid peg binding repeats a transaction endpoint"));
        }
        if !outputs.insert((peg.bitcoin_network, &peg.bitcoin_outpoint)) {
            return Err(invalid(
                "Liquid peg bindings repeat a Bitcoin outpoint; bind each output to one Liquid endpoint",
            ));
        }
        let outpoint: bitcoin::OutPoint =
            peg.bitcoin_outpoint
                .parse()
                .map_err(StorageError::invalid_because(
                    "Bitcoin peg outpoint is invalid",
                ))?;
        if outpoint.to_string() != peg.bitcoin_outpoint {
            return Err(invalid(
                "peg identities must use canonical lowercase transaction ids and outpoints",
            ));
        }
    }
    Ok(())
}

#[doc = "Checks each peg names a peg endpoint of an archived transaction; an unsynced connection"]
#[doc = "has no network, so it can bind no peg yet."]
fn validate_peg_endpoints(
    read: &EngineRead<'_>,
    network: Option<&str>,
    policy: &LiquidPolicy,
) -> Result<(), StorageError> {
    for binding in &policy.pegs {
        let network = network.ok_or_else(|| invalid(PEG_NOT_ARCHIVED))?;
        let transaction = liquid_transaction(read, network, &binding.liquid_txid)?;
        let exists = match binding.endpoint {
            clams_source::liquid_policy::LiquidPegEndpoint::Input(index) => transaction
                .input
                .get(
                    usize::try_from(index).map_err(StorageError::invalid_because(
                        "Liquid peg endpoint index is out of range",
                    ))?,
                )
                .is_some_and(|input| input.is_pegin),
            clams_source::liquid_policy::LiquidPegEndpoint::Output(index) => transaction
                .output
                .get(
                    usize::try_from(index).map_err(StorageError::invalid_because(
                        "Liquid peg endpoint index is out of range",
                    ))?,
                )
                .is_some_and(|output| output.pegout_data().is_some()),
        };
        if !exists {
            return Err(invalid(
                "Liquid peg endpoint does not name a peg input or output in the archived transaction",
            ));
        }
    }
    Ok(())
}

fn invalid(message: &str) -> StorageError {
    StorageError::InvalidInput(message.to_owned())
}

pub(crate) const fn bitcoin_policy_supported(kind: ConnectionKind) -> bool {
    matches!(
        kind,
        ConnectionKind::Address | ConnectionKind::XPub | ConnectionKind::Descriptor
    )
}

const PEG_NOT_ARCHIVED: &str = "Liquid peg transaction is not archived; sync it before binding";

pub(crate) fn liquid_transaction(
    read: &EngineRead<'_>,
    network: &str,
    txid: &str,
) -> Result<elements::Transaction, StorageError> {
    use elements::hashes::Hash as _;
    let parsed: elements::Txid = txid.parse().map_err(StorageError::invalid_because(
        "Liquid peg transaction id is invalid",
    ))?;
    if parsed.to_string() != txid {
        return Err(invalid(
            "Liquid peg transaction id must be canonical lowercase",
        ));
    }
    let bytes = read
        .view()
        .liquid_archive_transaction(network, parsed.to_byte_array())?
        .ok_or_else(|| invalid(PEG_NOT_ARCHIVED))?;
    elements::encode::deserialize(&bytes).map_err(StorageError::corrupt_because(
        "Liquid peg transaction is malformed",
    ))
}
