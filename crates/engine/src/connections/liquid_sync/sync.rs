#![doc = "Liquid sync entry point and the spec of one connection."]

use clams_electrum::Client;
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::catalogue::AssetDefinition;
use clams_storage_sqlite::{SqliteStorage, StopReason};
use elements::hashes::Hash as _;

use std::collections::BTreeMap;

use super::{
    error::LiquidSyncError,
    esplora_rpc::EsploraRpc,
    fold::LiquidScript,
    provider::Provider,
    rpc::{LiquidSyncLimits, Rpc},
    session::Session,
    tip::{TipRelation, relate},
};
use crate::connections::chain_sync::{
    ChainSyncKind, ChainSyncOutcome, SyncStats, has_rows_above_tip,
};

#[doc = "Everything a Liquid sync needs to know about one connection."]
#[non_exhaustive]
pub struct LiquidSyncSpec<'a> {
    #[doc = "Connection the archive rows belong to."]
    pub connection_id: ConnectionId,
    #[doc = "Genesis block hash stored at the first sync, which the source's block 0 must match; `None`"]
    #[doc = "stores the source's block 0."]
    pub genesis: Option<elements::BlockHash>,
    #[doc = "The connection's settings, which name or imply the network's policy asset."]
    pub settings: &'a clams_storage_sqlite::api::catalogue::LiquidDescriptorConnectionConfiguration,
    #[doc = "Identity for the network's L-BTC, registered by the first sync's first checkpoint."]
    pub liquid_bitcoin: clams_ledger::AssetId,
    #[doc = "The connection's finite script scope in member and index order."]
    pub scripts: &'a [LiquidScript],
    #[doc = "Validated viewing descriptors in member order."]
    pub viewing: &'a [clams_liquid_wallet::Slip77Descriptor],
    #[doc = "Response bounds for the session."]
    pub limits: LiquidSyncLimits,
    #[doc = "Time stamped on a completed scan or refresh, in Unix seconds."]
    pub completed_at: u64,
    #[doc = "The root revision a full resync started at: scan from the beginning, restamp every row and keep the"]
    #[doc = "stored position until the scan completes; `None` resumes the stored scan."]
    pub full_resync: Option<clams_ledger::Revision>,
}

impl<'a> LiquidSyncSpec<'a> {
    #[doc = "Builds a resuming Liquid archive sync specification."]
    #[must_use]
    pub const fn new(
        connection_id: ConnectionId,
        settings: &'a clams_storage_sqlite::api::catalogue::LiquidDescriptorConnectionConfiguration,
        liquid_bitcoin: clams_ledger::AssetId,
        scripts: &'a [LiquidScript],
        viewing: &'a [clams_liquid_wallet::Slip77Descriptor],
        limits: LiquidSyncLimits,
        completed_at: u64,
    ) -> Self {
        Self {
            connection_id,
            genesis: None,
            settings,
            liquid_bitcoin,
            scripts,
            viewing,
            limits,
            completed_at,
            full_resync: None,
        }
    }

    #[doc = "Binds the expected genesis block hash for a previously synced Liquid connection."]
    #[must_use]
    pub const fn with_genesis(mut self, genesis: Option<elements::BlockHash>) -> Self {
        self.genesis = genesis;
        self
    }

    #[doc = "Configures an optional full-resync root revision."]
    #[must_use]
    pub const fn with_full_resync(mut self, full_resync: Option<clams_ledger::Revision>) -> Self {
        self.full_resync = full_resync;
        self
    }
}

#[doc = "Syncs one Liquid connection's confirmed history through a single Electrum session."]
#[doc = ""]
#[doc = "Block 0 is read first and must match the stored genesis. The tip is subscribed once. A"]
#[doc = "missing, partial or differently scoped scan queries every configured script, a complete scan"]
#[doc = "is probed by script status, and a stored tip that left the best chain triggers one"]
#[doc = "all-or-nothing rescan. Each transaction, input parent and height is fetched at most once; every"]
#[doc = "batch is one checkpoint. `stop` is polled between batches and an early stop keeps every"]
#[doc = "checkpoint already committed."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Fails on transport, decoding or storage errors. Checkpoints committed before the failure stay,"]
#[doc = "so the next call resumes; a failed rescan commits nothing. A source serving another genesis"]
#[doc = "fails before any write."]
pub fn sync_liquid(
    client: &Client,
    store: &mut SqliteStorage,
    spec: &LiquidSyncSpec<'_>,
    stop: impl FnMut() -> Option<StopReason>,
) -> Result<ChainSyncOutcome, LiquidSyncError> {
    run(
        Provider::Electrum(Rpc::new(client, spec.limits)),
        store,
        spec,
        stop,
    )
}

#[doc = "Syncs one Liquid connection's confirmed history over Esplora, with up to eight requests in flight."]
#[doc = ""]
#[doc = "Scripts page with the provider's `last_seen` cursor and carry a `(tx_count, newest txid)` change"]
#[doc = "key. A complete scan whose stored tip hash is still the provider's tip costs the block 0 request"]
#[doc = "and one tip request, because confirmed history cannot change without a new block. Other rules"]
#[doc = "match [`sync_liquid`]."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Fails on transport, decoding or storage errors, like [`sync_liquid`]."]
pub fn sync_liquid_esplora(
    client: &clams_esplora::Client,
    store: &mut SqliteStorage,
    spec: &LiquidSyncSpec<'_>,
    stop: impl FnMut() -> Option<StopReason>,
) -> Result<ChainSyncOutcome, LiquidSyncError> {
    run(
        Provider::Esplora(EsploraRpc::new(client, spec.limits.max_response_bytes)),
        store,
        spec,
        stop,
    )
}

#[doc = "The network's genesis, read from the source's block 0, and the L-BTC a first sync registers."]
#[doc = ""]
#[doc = "Fails before any write when the source serves another genesis than the stored one, or when"]
#[doc = "neither the settings nor the known networks name a policy asset."]
fn network(
    provider: &Provider<'_>,
    spec: &LiquidSyncSpec<'_>,
) -> Result<(elements::BlockHash, Option<AssetDefinition>), LiquidSyncError> {
    let genesis = elements::BlockHash::from_byte_array(provider.header_at(0)?.hash);
    if let Some(stored) = spec.genesis
        && stored != genesis
    {
        return Err(LiquidSyncError::NetworkMismatch {
            stored,
            served: genesis,
        });
    }
    let reference = spec
        .settings
        .policy_asset_reference(&genesis)
        .ok_or(LiquidSyncError::UnknownPolicyAsset)?;
    let policy_asset = spec
        .genesis
        .is_none()
        .then(|| AssetDefinition::liquid_bitcoin(spec.liquid_bitcoin, reference))
        .transpose()?;
    Ok((genesis, policy_asset))
}

fn liquid_tip_relation(
    session: &mut Session<'_>,
    stored: Option<clams_storage_sqlite::ChainTip>,
    tip: &clams_storage_sqlite::LiquidHeader,
    rows_above_tip: bool,
) -> Result<TipRelation, LiquidSyncError> {
    if rows_above_tip {
        return Ok(TipRelation::Reorged);
    }
    match stored {
        Some(old) if tip.height > old.height => {
            let at_stored = session.rpc.header_at(old.height)?;
            session.stats.headers_fetched = session.stats.headers_fetched.saturating_add(1);
            Ok(relate(old, tip, Some(&at_stored)))
        }
        Some(old) => Ok(relate(old, tip, None)),
        None => Ok(TipRelation::Advanced),
    }
}

fn run(
    provider: Provider<'_>,
    store: &mut SqliteStorage,
    spec: &LiquidSyncSpec<'_>,
    mut stop: impl FnMut() -> Option<StopReason>,
) -> Result<ChainSyncOutcome, LiquidSyncError> {
    let (genesis, policy_asset) = network(&provider, spec)?;
    let stats = SyncStats {
        headers_fetched: 1,
        ..SyncStats::default()
    };
    let stored = if spec.full_resync.is_some() {
        None
    } else {
        store.load_scan_frontier(spec.connection_id)?
    };
    let mut session = Session {
        rpc: provider,
        coords: BTreeMap::new(),
        store,
        connection: spec.connection_id,
        network: genesis.to_string(),
        policy_asset,
        stats,
        full: spec.full_resync,
        scripts: spec.scripts.to_vec(),
        viewing: spec.viewing,
    };
    let complete = stored
        .as_ref()
        .filter(|stored| stored.completed_at.is_some());
    let rows_above_tip = complete
        .map(|stored| has_rows_above_tip(session.store, session.connection, stored.frontier.tip))
        .transpose()?
        .unwrap_or(false);
    if !rows_above_tip
        && let Some(complete) = complete
        && let Some(outcome) = session.unchanged_tip(spec, complete)?
    {
        return Ok(outcome);
    }
    let tip = session.rpc.tip()?;
    let use_dynamic = spec.scripts.is_empty()
        || spec.settings.members.iter().any(|member| {
            matches!(
                member.policy,
                clams_storage_sqlite::api::catalogue::WalletDiscoveryPolicy::GapLimited { .. }
            )
        });
    let Some(complete) = complete else {
        if use_dynamic {
            return session.scan(spec, &mut stop, &tip, ChainSyncKind::Scan);
        }
        let all: Vec<&LiquidScript> = spec.scripts.iter().collect();
        return session.catch_up(spec, &mut stop, &tip, &all, ChainSyncKind::Scan);
    };
    let relation = liquid_tip_relation(&mut session, complete.frontier.tip, &tip, rows_above_tip)?;
    if relation == TipRelation::Reorged {
        if use_dynamic {
            return session.scan(spec, &mut stop, &tip, ChainSyncKind::Reorg);
        }
        let all: Vec<&LiquidScript> = spec.scripts.iter().collect();
        return session.catch_up(spec, &mut stop, &tip, &all, ChainSyncKind::Reorg);
    }
    match session.refresh(spec, &mut stop, &tip, complete)? {
        Some(outcome) => Ok(outcome),
        None if use_dynamic => session.scan(spec, &mut stop, &tip, ChainSyncKind::Scan),
        None => {
            let all: Vec<&LiquidScript> = spec.scripts.iter().collect();
            session.catch_up(spec, &mut stop, &tip, &all, ChainSyncKind::Scan)
        }
    }
}
