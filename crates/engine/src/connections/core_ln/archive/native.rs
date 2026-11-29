#![doc = "Reads archived Core Lightning native records in pages for journal projection."]

use super::super::validated_core_ln_state;
use crate::cause::because;
use crate::{Engine, ProjectionError};
use bitcoin::Network;
use bitcoin::hex::DisplayHex as _;
use clams_bitcoin::archive::{
    ArchiveChannelKind, ArchiveEvidence, ArchiveOutPoint, ArchiveOwnershipTarget,
    ArchiveSourceWallet, ArchiveTransactionKind, BitcoinArchiveRecord as Record,
    BitcoinArchiveScope, ChainMovementInput, ChannelInput, CoverageInput, NativeTransactionInput,
    OwnershipInput,
};
use clams_ledger::ConnectionId;
use clams_source::{OriginalPayload, RecordEncoding};
use clams_storage_sqlite::LndRecordKind;
use clams_storage_sqlite::api::catalogue::ConnectionSettings;
use clams_storage_sqlite::api::{ConnectionKind, ConnectionState};

const PAGE_ROWS: usize = 1_000;

const fn invalid(message: &'static str) -> ProjectionError {
    ProjectionError::InvalidRequest(message)
}

#[doc = r" Node-reported tip height of the archived sync, labelled like the archive's archive scope."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CoreLnReportedTip {
    pub label: String,
    pub height: Option<u32>,
}

struct Archived {
    network: Network,
    label: String,
    tip: Option<u32>,
    complete: bool,
}

fn archived(engine: &Engine, connection: ConnectionId) -> Result<Archived, ProjectionError> {
    let read = engine.read().map_err(ProjectionError::SourceStorage)?;
    let descriptor = read
        .connection_descriptor(connection)
        .map_err(ProjectionError::SourceStorage)?
        .ok_or(invalid("Core Lightning connection is unavailable"))?;
    if descriptor.connection.kind != ConnectionKind::CoreLn
        || descriptor.connection.state != ConnectionState::Active
    {
        return Err(invalid(
            "Core Lightning source binding is unavailable or stale",
        ));
    }
    let configured = descriptor
        .configuration
        .as_ref()
        .and_then(|record| record.configuration.settings.as_ref())
        .is_some_and(|settings| matches!(settings, ConnectionSettings::CoreLn(_)));
    let network = if configured {
        validated_core_ln_state(&read, connection)
            .map_err(because(invalid(
                "Core Lightning source binding is unavailable or stale",
            )))?
            .settings
            .network
    } else {
        engine
            .store
            .stored_bitcoin_network(connection)
            .map_err(ProjectionError::SourceStorage)?
            .ok_or(invalid("Core Lightning archive has no bound network"))?
    };
    let resume = engine
        .store
        .read_cln_resume(connection)
        .map_err(ProjectionError::SourceStorage)?;
    let complete = resume.completed_at.is_some();
    if !complete
        && !engine
            .store
            .has_node_archive_records(connection)
            .map_err(ProjectionError::SourceStorage)?
    {
        return Err(invalid(
            "Core Lightning archive has no completed sync or imported records",
        ));
    }
    let data_revision = read
        .view()
        .connection_data_revision(connection)
        .map_err(ProjectionError::SourceStorage)?;
    Ok(Archived {
        network,
        label: clams_storage_sqlite::api::archive::archive_run_id(
            &connection.to_string(),
            data_revision,
        ),
        tip: resume.tip,
        complete,
    })
}

#[doc = r" Reads the node-reported tip of the connection's completed sync."]
pub(crate) fn reported_tip(
    engine: &Engine,
    connection: ConnectionId,
) -> Result<CoreLnReportedTip, ProjectionError> {
    let archived = archived(engine, connection)?;
    Ok(CoreLnReportedTip {
        label: archived.label,
        height: archived.tip,
    })
}

fn visit_records(
    engine: &Engine,
    connection: ConnectionId,
    kind: LndRecordKind,
    mut visit: impl FnMut(&[u8], Vec<u8>) -> Result<(), ProjectionError>,
) -> Result<(), ProjectionError> {
    let mut after: Option<Vec<u8>> = None;
    loop {
        let page = engine
            .store
            .lnd_records_page(connection, kind, after.as_deref(), PAGE_ROWS)
            .map_err(ProjectionError::SourceStorage)?;
        let Some(last) = page.last() else {
            return Ok(());
        };
        after = Some(last.provider_id.clone());
        for stored in page {
            visit(&stored.provider_id, stored.record.bytes)?;
        }
    }
}

fn payload(bytes: Vec<u8>) -> OriginalPayload {
    OriginalPayload::new(bytes, RecordEncoding::Json)
}

fn outpoint_of(provider_id: &[u8], prefix: &[u8]) -> Result<String, ProjectionError> {
    provider_id
        .strip_prefix(prefix)
        .and_then(|rest| std::str::from_utf8(rest).into_iter().next())
        .map(str::to_owned)
        .ok_or(invalid(
            "archived Core Lightning channel identity is invalid",
        ))
}

#[doc = r" The archive record of one archived Core Lightning wallet transaction, named by the archive `source`."]
pub(crate) fn native_transaction(
    source: &str,
    entry: &clams_storage_sqlite::HistoryEntry,
) -> Result<Record, ProjectionError> {
    let txid = entry.txid.to_string();
    let row = serde_json::json!({
        "hash": txid,
        "rawtx": entry.bytes.to_lower_hex_string(),
        "blockheight": entry.height,
    });
    Ok(Record::NativeTransaction(NativeTransactionInput {
        evidence: ArchiveEvidence {
            source: source.to_owned(),
            record: format!("transaction:{txid}"),
        },
        kind: ArchiveTransactionKind::ClnListTransactions,
        payload: payload(serde_json::to_vec(&row)?),
    }))
}

#[doc = r" The transaction id text of the transaction record `evidence` names, when the archive `source` wrote it."]
pub(crate) fn row_txid<'a>(source: &str, evidence: &'a ArchiveEvidence) -> Option<&'a str> {
    if evidence.source != source {
        return None;
    }
    evidence.record.strip_prefix("transaction:")
}

#[doc = r" A completed native-history sync's scope and its non-transaction archive records: channels,"]
#[doc = r" wallet output ownership, channel coverage and chain movements, in archive order."]
pub(crate) struct NativeArchive {
    pub scope: BitcoinArchiveScope,
    pub network: bitcoin::Network,
    pub source: String,
    pub facts: Vec<Record>,
}

#[doc = r" Reads the scope and non-transaction records of a completed native-history sync."]
pub(crate) fn native_archive(
    engine: &Engine,
    connection: ConnectionId,
) -> Result<NativeArchive, ProjectionError> {
    let archived = archived(engine, connection)?;
    let source = super::super::native_wallet_source(connection);
    let evidence = |kind: &str, id: &str| ArchiveEvidence {
        source: source.clone(),
        record: format!("{kind}:{id}"),
    };
    let scope = BitcoinArchiveScope {
        snapshot: ArchiveEvidence {
            source: source.clone(),
            record: archived.label.clone(),
        },
        network: archived.network.to_string(),
        sources: vec![ArchiveSourceWallet {
            source: source.clone(),
            wallet: connection,
        }],
        providers: Vec::new(),
        range_start: None,
        range_end: None,
        transaction_history_complete: archived.complete,
    };
    let mut records = Vec::new();
    for (kind, channel_kind, label, prefix) in [
        (
            LndRecordKind::Channels(clams_storage_sqlite::LndChannelState::Closed),
            ArchiveChannelKind::ClnClosedChannel,
            "closed",
            &b"closed:"[..],
        ),
        (
            LndRecordKind::Channels(clams_storage_sqlite::LndChannelState::Open),
            ArchiveChannelKind::ClnPeerChannel,
            "peer",
            &b"peer:"[..],
        ),
    ] {
        visit_records(engine, connection, kind, |provider_id, bytes| {
            records.push(Record::Channel(ChannelInput {
                evidence: evidence(label, &outpoint_of(provider_id, prefix)?),
                kind: channel_kind,
                payload: payload(bytes),
            }));
            Ok(())
        })?;
    }
    visit_records(
        engine,
        connection,
        LndRecordKind::WalletOutputs,
        |provider_id, bytes| {
            let point = output_point(provider_id)?;
            records.push(Record::Ownership(OwnershipInput {
                evidence: evidence("output", &format!("{}:{}", point.txid, point.vout)),
                target: ArchiveOwnershipTarget::OutPoint(point),
                owned: true,
                payload: payload(bytes),
            }));
            Ok(())
        },
    )?;
    records.push(Record::ChannelCoverage(CoverageInput {
        complete: archived.complete,
        evidence: evidence("channel-index", &archived.label),
        payload: payload(serde_json::to_vec(&serde_json::json!({
            "archive": archived.label,
        }))?),
    }));
    visit_records(
        engine,
        connection,
        LndRecordKind::ChainMoves,
        |provider_id, bytes| {
            let index = provider_id
                .rsplit(|byte| *byte == b':')
                .next()
                .and_then(|text| std::str::from_utf8(text).into_iter().next())
                .ok_or(invalid(
                    "archived Core Lightning movement identity is invalid",
                ))?;
            records.push(Record::ChainMovement(ChainMovementInput {
                evidence: evidence("chain-movement", index),
                payload: payload(bytes),
            }));
            Ok(())
        },
    )?;
    Ok(NativeArchive {
        scope,
        network: archived.network,
        source,
        facts: records,
    })
}

#[doc = r" Builds every Bitcoin archive record of a completed native-history sync: scope, wallet"]
#[doc = r" transactions, then the channel and movement records."]
pub(crate) fn native_records(
    engine: &Engine,
    connection: ConnectionId,
) -> Result<Vec<Record>, ProjectionError> {
    let archive = native_archive(engine, connection)?;
    let mut records = vec![Record::Scope(archive.scope)];
    let mut failure = None;
    engine
        .store
        .visit_chain_history(connection, archive.network, |entry| {
            match native_transaction(&archive.source, &entry) {
                Ok(record) => records.push(record),
                Err(error) => failure = Some(error),
            }
            Ok(())
        })
        .map_err(ProjectionError::SourceStorage)?;
    if let Some(error) = failure {
        return Err(error);
    }
    records.extend(archive.facts);
    Ok(records)
}

fn output_point(provider_id: &[u8]) -> Result<ArchiveOutPoint, ProjectionError> {
    let bad = || invalid("archived Core Lightning wallet output identity is invalid");
    let rest = provider_id.strip_prefix(b"output:").ok_or_else(bad)?;
    let (txid, vout) = rest.split_at_checked(32).ok_or_else(bad)?;
    let mut hash = [0_u8; 32];
    hash.copy_from_slice(txid);
    let vout: [u8; 4] = vout.try_into().map_err(ProjectionError::invalid_because(
        "archived Core Lightning wallet output identity is invalid",
    ))?;
    Ok(ArchiveOutPoint {
        txid: <bitcoin::Txid as bitcoin::hashes::Hash>::from_byte_array(hash).to_string(),
        vout: u32::from_be_bytes(vout),
    })
}
