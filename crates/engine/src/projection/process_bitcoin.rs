#![doc = r" One network-wide ordinary Bitcoin preparation from retained owned sources."]

mod archive;
mod core_ln_tip;
mod eligible;
mod group;
mod incremental;
mod issues;
mod lnd;
mod native_origin;
mod network;
mod node_wallet;
mod scan;
mod units;

#[doc = r" Internal deterministic scope identity for one combined journal-process view."]
#[doc = r" It authorizes only the aggregate scope snapshot, never source evidence rows."]
pub(crate) const JOURNAL_PROCESS_SNAPSHOT_SOURCE: &str = "clams:journal-process:v1";

use crate::projection::PushJournal;
pub(crate) use group::{EvidenceGroup, SpendCandidate, archive_record_provenance};
use std::collections::BTreeMap;

use clams_bitcoin::archive::{ArchiveEvidence, BitcoinArchiveRecord, BitcoinArchiveScope};
use clams_journal::artifact::UnitIssue;
use clams_ledger::ConnectionId;
use clams_source::{SourceVersion, transactions::NativeTransactionLimits};
use clams_storage_sqlite::api::ConnectionKind;
use clams_storage_sqlite::api::connection_policy::UnknownCounterpartyAccounts;

use crate::{CancellationToken, Engine, ProjectionError};

use super::bitcoin::{BitcoinArchiveOptions, outcomes};

pub(super) struct Source {
    pub connection_id: ConnectionId,
    pub kind: ConnectionKind,
    #[doc = r" Combined configured-wallet and retained-source scope used by root preparation."]
    pub scope: BitcoinArchiveScope,
    lnd: Option<LndSource>,
    #[doc = r" The connection's Bitcoin policy, whose records follow its archive."]
    policy: Option<clams_bitcoin::policy::BitcoinWalletPolicy>,
    #[doc = r" The connection's accounts for unknown receipts and sends."]
    accounts: Option<UnknownCounterpartyAccounts>,
    #[doc = r" Tip reported by the same Core Lightning run that produced the archive."]
    core_ln_tip: Option<u32>,
}

struct LndSource {
    source_version: SourceVersion,
    provider_source: String,
    wallet_source: String,
    #[doc = r" Whether the user attached an on-chain source that hydrates closing transactions."]
    onchain_source_attached: bool,
    limits: super::lnd_bitcoin_archive::LndWalletArchiveLimits,
    archive: crate::connections::lnd::archive::ArchiveInput,
}

pub(super) use eligible::eligible_wallet_scope;
use native_origin::native_origin;

pub(super) struct Prepared {
    pub unit_issues: Vec<UnitIssue>,
}

impl Source {
    pub(super) fn capture(
        engine: &Engine,
        connection_id: ConnectionId,
        kind: ConnectionKind,
    ) -> Result<Self, ProjectionError> {
        let mut archive = archive::source_archive(engine, connection_id, kind)?;
        let Some(Ok(BitcoinArchiveRecord::Scope(scope))) = archive.next() else {
            return Err(invalid("retained Bitcoin archive has no leading scope"));
        };
        let archive_scope = scope;
        let mut scope = archive_scope.clone();
        let stored = engine
            .read()
            .and_then(|read| read.connection_policy(connection_id))
            .map_err(ProjectionError::SourceStorage)?
            .map(|stored| stored.policy);
        let accounts = stored
            .as_ref()
            .and_then(|policy| policy.unknown_counterparties.clone());
        let policy = stored.and_then(|policy| policy.bitcoin);
        if policy.is_some() {
            scope
                .providers
                .push(crate::connections::bitcoin_policy::policy_source(
                    connection_id,
                ));
            scope
                .sources
                .push(clams_bitcoin::archive::ArchiveSourceWallet {
                    source: crate::connections::bitcoin_policy::policy_wallet_source(connection_id),
                    wallet: connection_id,
                });
        }
        let core_ln_tip = core_ln_tip::capture(engine, connection_id, kind, &archive_scope)?;
        Ok(Self {
            connection_id,
            kind,
            scope,
            lnd: None,
            policy,
            accounts,
            core_ln_tip,
        })
    }

    #[doc = r" Captures a validated native LND run under its explicit wallet owner and provider."]
    #[doc = r" LND block metadata remains review evidence and never establishes chain membership."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects malformed or stale LND configuration and retained run authority."]
    pub(super) fn capture_lnd(
        engine: &Engine,
        connection_id: ConnectionId,
    ) -> Result<Option<Self>, ProjectionError> {
        let read = engine.read().map_err(ProjectionError::SourceStorage)?;
        let state = crate::connections::lnd::validated_lnd_state(&read, connection_id).map_err(
            ProjectionError::invalid_because("LND configuration or run is unavailable or changed"),
        )?;
        if !state.settings.profile.includes_native() {
            return Ok(None);
        }
        let Some(origin) = native_origin(engine, &state)? else {
            return Ok(None);
        };
        let provider_source = format!(
            "lnd-native:{connection_id}:{}:{}",
            transport_name(state.settings.transport),
            origin.label
        );
        let wallet_source = crate::connections::lnd::wallet_source(connection_id);
        let scope = BitcoinArchiveScope {
            snapshot: ArchiveEvidence {
                source: provider_source.clone(),
                record: origin.snapshot_record,
            },
            network: state.settings.network.to_string(),
            sources: vec![clams_bitcoin::archive::ArchiveSourceWallet {
                source: wallet_source.clone(),
                wallet: connection_id,
            }],
            providers: vec![provider_source.clone()],
            range_start: None,
            range_end: None,
            transaction_history_complete: true,
        };
        let max_payload_bytes = crate::connections::lnd::MAX_RESPONSE_BYTES;
        let max_output_claims_per_transaction = native_origin::MAX_OUTPUT_CLAIMS_PER_TRANSACTION;
        let max_channel_rows = usize::from(crate::connections::lnd::MAX_OPEN_CHANNELS)
            .checked_add(usize::from(crate::connections::lnd::MAX_CLOSED_CHANNELS))
            .ok_or(invalid("LND channel row limit overflow"))?;
        Ok(Some(Self {
            connection_id,
            kind: ConnectionKind::Lnd,
            scope,
            policy: None,
            accounts: engine
                .read()
                .and_then(|read| read.connection_policy(connection_id))
                .map_err(ProjectionError::SourceStorage)?
                .and_then(|stored| stored.policy.unknown_counterparties),
            core_ln_tip: None,
            lnd: Some(LndSource {
                source_version: origin.source_version,
                provider_source,
                wallet_source,
                onchain_source_attached: state.settings.onchain_source_id.is_some(),
                archive: origin.archive,
                limits: super::lnd_bitcoin_archive::LndWalletArchiveLimits {
                    native: NativeTransactionLimits {
                        max_payload_bytes,
                        max_transaction_bytes: max_payload_bytes,
                    },
                    max_output_claims_per_transaction,
                    max_channel_rows,
                },
            }),
        }))
    }

    #[doc = r" Whether this source is an xpub, descriptor or Address wallet: a finite set of"]
    #[doc = r" scripts with no channels, whose transactions take the ordinary-wallet fallbacks."]
    fn is_ordinary_wallet(&self) -> bool {
        matches!(
            self.kind,
            ConnectionKind::Descriptor | ConnectionKind::XPub | ConnectionKind::Address
        )
    }
}

const fn transport_name(
    transport: clams_storage_sqlite::api::catalogue::LndTransport,
) -> &'static str {
    match transport {
        clams_storage_sqlite::api::catalogue::LndTransport::Rest => "rest",
        clams_storage_sqlite::api::catalogue::LndTransport::Grpc => "grpc",
        clams_storage_sqlite::api::catalogue::LndTransport::Lnc => "lnc",
    }
}

#[doc = r" The records each Bitcoin source holds, and how many sources share its network."]
pub(super) struct BitcoinTally {
    records: BTreeMap<ConnectionId, u64>,
    networks: BTreeMap<ConnectionId, (String, usize)>,
}

impl BitcoinTally {
    #[doc = r" The archive records the source's archive holds."]
    pub(super) fn records(&self, connection: ConnectionId) -> u64 {
        self.records.get(&connection).copied().unwrap_or(0)
    }

    #[doc = r" The on-chain issues no connection owns on the network of `connection`, when it is the only"]
    #[doc = r" source there and so owns them."]
    pub(super) fn sole_source_issues(
        &self,
        connection: ConnectionId,
        unowned: &BTreeMap<String, u64>,
    ) -> u64 {
        match self.networks.get(&connection) {
            Some((network, 1)) => unowned.get(network).copied().unwrap_or(0),
            Some(_) | None => 0,
        }
    }
}

#[doc = r" Counts the archive records of every source's archive, network by network."]
pub(super) fn record_counts(
    engine: &Engine,
    sources: Vec<Source>,
) -> Result<BitcoinTally, ProjectionError> {
    let mut groups = BTreeMap::<String, Vec<Source>>::new();
    for source in sources {
        groups
            .entry(source.scope.network.clone())
            .or_default()
            .push(source);
    }
    let mut tally = BitcoinTally {
        records: BTreeMap::new(),
        networks: BTreeMap::new(),
    };
    for (network, group) in groups {
        let (scope, _) = network::archive_scope(&network, &group);
        let mut scan = scan::Scan::open(
            engine,
            &group,
            scope,
            network::ordinary_wallet_group(&group),
        )?;
        let counts = scan.count_records()?;
        for (source, records) in group.iter().zip(counts) {
            tally.records.insert(source.connection_id, records);
            tally
                .networks
                .insert(source.connection_id, (network.clone(), group.len()));
        }
    }
    Ok(tally)
}

pub(super) fn prepare(
    engine: &Engine,
    sources: Vec<Source>,
    sorter: &mut PushJournal<'_>,
    cancellation: &CancellationToken,
    mut dirty: Option<&mut super::dirty::Dirty>,
) -> Result<Prepared, ProjectionError> {
    let mut networks = BTreeMap::<String, Vec<Source>>::new();
    for source in sources {
        networks
            .entry(source.scope.network.clone())
            .or_default()
            .push(source);
    }
    let mut prepared = Prepared {
        unit_issues: Vec::new(),
    };
    for (network, group) in networks {
        network::run(
            network::Inputs {
                engine,
                network: &network,
                group: &group,
                sorter,
                cancellation,
                dirty: dirty.as_deref_mut(),
            },
            &mut prepared,
        )?;
    }
    Ok(prepared)
}

const fn invalid(message: &'static str) -> ProjectionError {
    ProjectionError::InvalidRequest(message)
}
