#![doc = r" The node wallet transactions that spend each LND closing transaction, read from the archive before processing."]

use std::collections::{BTreeMap, BTreeSet};

use bitcoin::{Transaction, Txid, hashes::Hash as _};
use clams_bitcoin::archive::ArchiveEvidence;
use clams_ledger::ConnectionId;
use clams_source::{DatasetKind, OriginalPayload, routing::decode_lnd_closed_channel_record};

use crate::{Engine, ProjectionError};

use super::super::super::{LndSource, Source, invalid, lnd::archive_source};

#[doc = r" Attached transactions read per page while finding the wallet transactions that spend a close."]
const HISTORY_PAGE_ROWS: usize = 500;

#[doc = r" One node wallet transaction that spends a closing transaction, with the row evidence naming it."]
pub(in crate::projection::process_bitcoin) struct Spender {
    pub evidence: ArchiveEvidence,
    pub transaction: Transaction,
}

#[doc = r" Wallet transactions spending each closing transaction, by connection and closing transaction."]
#[derive(Default)]
pub(in crate::projection::process_bitcoin) struct Spenders {
    by_close: BTreeMap<(ConnectionId, Txid), Vec<Spender>>,
}

impl Spenders {
    #[doc = r" Reads the spenders of every closing transaction the LND sources' closed-channel rows name."]
    pub(super) fn load(engine: &Engine, sources: &[Source]) -> Result<Self, ProjectionError> {
        let mut spenders = Self::default();
        for source in sources {
            if let Some(lnd) = &source.lnd {
                spenders.load_connection(engine, source.connection_id, lnd)?;
            }
        }
        Ok(spenders)
    }

    #[doc = r" The wallet transactions of `connection` spending `closing`, in transaction id text order."]
    pub(super) fn of(&self, connection: ConnectionId, closing: Txid) -> &[Spender] {
        self.by_close
            .get(&(connection, closing))
            .map_or(&[], Vec::as_slice)
    }

    fn load_connection(
        &mut self,
        engine: &Engine,
        connection_id: ConnectionId,
        lnd: &LndSource,
    ) -> Result<(), ProjectionError> {
        let closing = closing_txids(engine, connection_id, lnd)?;
        if closing.is_empty() {
            return Ok(());
        }
        let network = lnd.archive.binding.network();
        let wallet = engine
            .store
            .lnd_wallet_rows(connection_id)
            .map_err(ProjectionError::SourceStorage)?
            .into_iter()
            .map(|row| row.txid)
            .collect::<BTreeSet<_>>();
        let mut found = Vec::new();
        let mut after = None;
        loop {
            let page = engine
                .store
                .chain_history_page(connection_id, network, after, HISTORY_PAGE_ROWS)
                .map_err(ProjectionError::SourceStorage)?;
            let Some(last) = page.last() else {
                break;
            };
            after = Some((last.height, last.txid));
            for entry in page.iter().filter(|entry| wallet.contains(&entry.txid)) {
                let transaction: Transaction = bitcoin::consensus::deserialize(&entry.bytes)
                    .map_err(ProjectionError::invalid_because(
                        "archived LND wallet transaction does not decode; resync the connection",
                    ))?;
                found.push((entry.txid.to_string(), transaction));
            }
        }
        found.sort_by(|left, right| left.0.cmp(&right.0));
        for (text, transaction) in found {
            let spent = transaction
                .input
                .iter()
                .map(|input| input.previous_output.txid)
                .filter(|parent| closing.contains(parent))
                .collect::<BTreeSet<_>>();
            for parent in spent {
                self.by_close
                    .entry((connection_id, parent))
                    .or_default()
                    .push(Spender {
                        evidence: ArchiveEvidence {
                            source: lnd.provider_source.clone(),
                            record: format!("lnd-transaction:{text}"),
                        },
                        transaction: transaction.clone(),
                    });
            }
        }
        Ok(())
    }
}

fn closing_txids(
    engine: &Engine,
    connection_id: ConnectionId,
    lnd: &LndSource,
) -> Result<BTreeSet<Txid>, ProjectionError> {
    let source = archive_source(&engine.store, connection_id, &lnd.archive);
    let mut closing = BTreeSet::new();
    crate::connections::lnd::archive::visit_archived_records(
        &source,
        DatasetKind::ClosedChannels,
        clams_source::CURRENT_DECODER_VERSION,
        crate::connections::archived_record::Rows::All,
        |archived, _| {
            let payload = OriginalPayload::new(archived.bytes, archived.encoding);
            let record =
                decode_lnd_closed_channel_record(&payload, lnd.limits.native.max_payload_bytes)
                    .map_err(ProjectionError::invalid_because(
                        "retained LND closed channel does not decode; resync the connection",
                    ))?;
            closing.extend(
                record
                    .closing_txid()
                    .filter(|txid| *txid != Txid::all_zeros()),
            );
            Ok(())
        },
    )?;
    if closing.len() > lnd.limits.max_channel_rows {
        return Err(invalid(
            "LND closing transactions exceed the channel row limit",
        ));
    }
    Ok(closing)
}
