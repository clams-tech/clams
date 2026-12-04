#![doc = "LND channel observation records for root-process Bitcoin archive."]

use crate::connections::archived_record::ArchivedRecord;
use bitcoin::OutPoint;
use clams_bitcoin::archive::{ArchiveEvidence, BitcoinArchiveRecord, CoverageInput};
use clams_ledger::ConnectionId;
use clams_source::{DatasetKind, OriginalPayload, RecordEncoding};

use crate::{Engine, ProjectionError};

use super::{LndSource, invalid};

mod wallet;
pub(super) use wallet::WalletFacts;

fn channel_observation_records(
    dataset: DatasetKind,
    lnd: &LndSource,
    tracker: &mut super::super::lnd_bitcoin_archive::LndChannelFundingTracker,
    archived: ArchivedRecord,
) -> Result<Vec<BitcoinArchiveRecord>, ProjectionError> {
    use super::super::lnd_bitcoin_archive::channel_funding_records;

    if archived.source_version != lnd.source_version {
        return Err(invalid("retained LND row has a different source version"));
    }
    let row_evidence = ArchiveEvidence {
        source: lnd.provider_source.clone(),
        record: archived.source_id.as_str().to_owned(),
    };
    let payload = OriginalPayload::new(archived.bytes, archived.encoding);
    match dataset {
        DatasetKind::OpenChannels | DatasetKind::ClosedChannels => {
            let outpoint = decode_channel_outpoint(&payload, dataset, lnd)?;
            channel_funding_records(tracker, outpoint, row_evidence, &payload, lnd.limits)
        }
        DatasetKind::Transactions
        | DatasetKind::Forwards
        | DatasetKind::Payments
        | DatasetKind::Invoices
        | DatasetKind::Channels
        | DatasetKind::ChannelMovements
        | DatasetKind::ChainMovements => Err(invalid("unsupported archived LND dataset")),
    }
}

fn decode_channel_outpoint(
    payload: &clams_source::OriginalPayload,
    dataset: DatasetKind,
    lnd: &LndSource,
) -> Result<OutPoint, ProjectionError> {
    match payload.encoding {
        RecordEncoding::Json => clams_source::lnd_rest::identify_lnd_channel(payload, dataset)
            .map(|identity| identity.funding_outpoint())
            .map_err(ProjectionError::invalid_because(
                "retained LND channel row is invalid",
            )),
        RecordEncoding::Protobuf => {
            let max_payload_bytes = u64::try_from(lnd.limits.native.max_payload_bytes).map_err(
                ProjectionError::invalid_because("LND payload limit exceeds u64"),
            )?;
            clams_source::decode_lnd_grpc_channel_funding_outpoint(
                payload,
                dataset,
                max_payload_bytes,
            )
            .map_err(ProjectionError::invalid_because(
                "retained LND channel row is invalid",
            ))
        }
        RecordEncoding::BitcoinConsensus | RecordEncoding::OpaqueBytes | _ => {
            Err(invalid("retained LND channel encoding is invalid"))
        }
    }
}

#[doc = r" The records of the open and closed channel rows of an LND connection's completed sync and"]
#[doc = r" how many rows there were."]
pub(super) fn channel_records(
    engine: &Engine,
    connection_id: ConnectionId,
    lnd: &LndSource,
) -> Result<(Vec<BitcoinArchiveRecord>, u64), ProjectionError> {
    use super::super::lnd_bitcoin_archive::LndChannelFundingTracker;
    let source = archive_source(&engine.store, connection_id, &lnd.archive);
    let mut tracker = LndChannelFundingTracker::new(lnd.limits.max_channel_rows);
    let mut records = Vec::new();
    let mut rows = 0_u64;
    for dataset in [DatasetKind::OpenChannels, DatasetKind::ClosedChannels] {
        crate::connections::lnd::archive::visit_archived_records(
            &source,
            dataset,
            clams_source::CURRENT_DECODER_VERSION,
            crate::connections::archived_record::Rows::All,
            |archived, _| {
                records.extend(channel_observation_records(
                    dataset,
                    lnd,
                    &mut tracker,
                    archived,
                )?);
                rows = rows
                    .checked_add(1)
                    .ok_or(invalid("LND native source count overflow"))?;
                Ok(())
            },
        )?;
    }
    Ok((records, rows))
}

#[doc = r" The complete channel-index assertion of an LND connection whose completed sync archived"]
#[doc = r" every open and closed channel row, made for its wallet feed."]
pub(super) fn channel_coverage(lnd: &LndSource) -> BitcoinArchiveRecord {
    BitcoinArchiveRecord::ChannelCoverage(CoverageInput {
        complete: true,
        evidence: ArchiveEvidence {
            source: lnd.wallet_source.clone(),
            record: "channel-index".to_owned(),
        },
        payload: OriginalPayload::new(br#"{"complete":true}"#.to_vec(), RecordEncoding::Json),
    })
}

#[doc = r" The archived-record reader of an LND connection's completed sync."]
pub(super) fn archive_source<'a>(
    store: &'a clams_storage_sqlite::SqliteStorage,
    connection_id: ConnectionId,
    archive: &'a crate::connections::lnd::archive::ArchiveInput,
) -> crate::connections::lnd::archive::ArchiveSource<'a> {
    crate::connections::lnd::archive::ArchiveSource {
        store,
        binding: &archive.binding,
        connection_id,
    }
}
