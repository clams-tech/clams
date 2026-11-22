#![doc = r" Payment-hash groups read through the link keys of the prepared movements."]

use super::members::{Family, Member, Members};
use super::{Sink, archive, nwc, phoenixd};
use crate::Engine;
use crate::projection::archive_materialization::{Authorities, Seen};
use crate::projection::settlements::root::{GroupOptions, emit_group};
use crate::projection::{
    ArchivedSettlementFact, ArchivedSettlementRecord, CancellationToken, ProjectionError,
};
use clams_ledger::ConnectionId;
use clams_source::DatasetKind;
use clams_storage_sqlite::{
    LN_INVOICE_ORIGIN, LN_PAYMENT_ORIGIN, LinkedMovement, LinkedMovementCursor, MovementLinkKind,
    NWC_TRANSACTION_ORIGIN, PHOENIXD_PAYMENT_ORIGIN,
};
use std::collections::{BTreeMap, BTreeSet, HashMap};

const PAGE: usize = 4_096;

#[doc = r" What the archived records of a run of linked movements yield, read and decoded in bulk ahead of"]
#[doc = r" their groups and taken out as each group is emitted."]
type Prefetched = HashMap<(ConnectionId, u32, Vec<u8>), Seen>;

type Wanted<'a> = (&'a Member, DatasetKind, Vec<Vec<u8>>);

fn archive_dataset(origin_kind: u32) -> Option<DatasetKind> {
    match origin_kind {
        LN_INVOICE_ORIGIN => Some(DatasetKind::Invoices),
        LN_PAYMENT_ORIGIN => Some(DatasetKind::Payments),
        _ => None,
    }
}

#[doc = r" Reads and decodes the archived invoices and payments among `movements` in bulk."]
fn prefetch(
    engine: &Engine,
    members: &Members,
    movements: &[LinkedMovement],
    prefetched: &mut Prefetched,
    authorities: &mut Authorities,
) -> Result<(), ProjectionError> {
    let mut wanted: BTreeMap<(ConnectionId, u32), Wanted<'_>> = BTreeMap::new();
    for movement in movements {
        if let Some(member) = members.of(movement.connection_id)
            && matches!(member.family, Family::Archive(_))
            && let Some(dataset) = archive_dataset(movement.origin_kind)
        {
            wanted
                .entry((movement.connection_id, movement.origin_kind))
                .or_insert_with(|| (member, dataset, Vec::new()))
                .2
                .push(movement.origin_id.clone());
        }
    }
    for ((connection, origin_kind), (member, dataset, ids)) in wanted {
        let Family::Archive(plan) = &member.family else {
            continue;
        };
        let seen = archive::seen_many(engine, plan, dataset, &ids, authorities)?;
        for (id, seen) in ids.into_iter().zip(seen) {
            prefetched.insert((connection, origin_kind, id), seen);
        }
    }
    Ok(())
}

fn load(
    engine: &Engine,
    member: &Member,
    movement: &LinkedMovement,
    prefetched: &mut Prefetched,
) -> Result<Seen, ProjectionError> {
    match (&member.family, movement.origin_kind) {
        (Family::Archive(_), LN_INVOICE_ORIGIN | LN_PAYMENT_ORIGIN) => Ok(prefetched
            .remove(&(
                movement.connection_id,
                movement.origin_kind,
                movement.origin_id.clone(),
            ))
            .unwrap_or_else(Seen::none)),
        (Family::Nwc(policy), NWC_TRANSACTION_ORIGIN) => {
            nwc::seen(engine, member.connection_id, policy, &movement.origin_id)
        }
        (Family::Phoenixd, PHOENIXD_PAYMENT_ORIGIN) => {
            phoenixd::seen(engine, member.connection_id, &movement.origin_id)
        }
        (Family::Archive(_) | Family::Nwc(_) | Family::Phoenixd, _) => Ok(Seen::none()),
    }
}

fn is_unpaired_invoice(records: &[ArchivedSettlementRecord]) -> bool {
    matches!(records, [record] if matches!(record.fact, ArchivedSettlementFact::Invoice(_)))
}

type Loaded<'a> = Vec<(&'a Member, Seen)>;

#[doc = r" Adds a Core Lightning payment part to a partition whose only record is one invoice, when that"]
#[doc = r" part is the only complete part under the hash there; it is then not journaled alone. Any other"]
#[doc = r" mix of parts keeps journaling each part by itself."]
fn join_part<'a>(
    loaded: &mut Loaded<'a>,
    partitions: &mut BTreeMap<&'a str, Vec<ArchivedSettlementRecord>>,
) {
    let mut parts: BTreeMap<&'a str, Vec<usize>> = BTreeMap::new();
    for (index, (member, seen)) in loaded.iter().enumerate() {
        if seen.part.is_some()
            && partitions
                .get(member.partition.as_str())
                .is_some_and(|records| is_unpaired_invoice(records))
        {
            parts.entry(&member.partition).or_default().push(index);
        }
    }
    for (partition, indices) in parts {
        if let ([_], Some(records), Some((_, seen))) = (
            indices.as_slice(),
            partitions.get_mut(partition),
            indices.first().and_then(|index| loaded.get_mut(*index)),
        ) && let Some(part) = seen.part.take()
        {
            records.push(part);
            seen.projection = None;
        }
    }
}

fn emit(
    engine: &Engine,
    members: &Members,
    options: &GroupOptions<'_>,
    movements: &[LinkedMovement],
    sink: &mut Sink<'_>,
    prefetched: &mut Prefetched,
) -> Result<(), ProjectionError> {
    let Some(first) = movements.first() else {
        return Ok(());
    };
    let correlation = String::from_utf8(first.key.clone()).map_err(
        ProjectionError::invalid_because("a payment-hash link key is not text"),
    )?;
    let mut loaded: Loaded<'_> = Vec::new();
    for movement in movements {
        if let Some(member) = members.of(movement.connection_id) {
            loaded.push((member, load(engine, member, movement, prefetched)?));
        }
    }
    let mut payers = BTreeSet::new();
    let mut partitions: BTreeMap<&str, Vec<ArchivedSettlementRecord>> = BTreeMap::new();
    for (member, seen) in &mut loaded {
        if let Some(record) = seen.settled.take() {
            if matches!(record.fact, ArchivedSettlementFact::Payment(_)) {
                payers.insert(member.connection_id);
            }
            partitions
                .entry(&member.partition)
                .or_default()
                .push(record);
        }
    }
    loaded.retain(|(member, seen)| seen.part.is_none() || !payers.contains(&member.connection_id));
    join_part(&mut loaded, &mut partitions);
    for (partition, mut records) in partitions {
        records.sort_by(|left, right| {
            (&left.source_id, &left.connection_id).cmp(&(&right.source_id, &right.connection_id))
        });
        emit_group(&records, partition, &correlation, options, sink)?;
    }
    for (member, seen) in loaded {
        if let Some(projection) = seen.projection {
            sink.projection(member.connection_id, projection)?;
        }
    }
    Ok(())
}

#[doc = r" Journals every group of records that settle under one payment hash, and every record that carries"]
#[doc = r" a payment hash but settles in no group."]
pub(super) fn project_groups(
    engine: &Engine,
    members: &Members,
    sink: &mut Sink<'_>,
    authorities: &mut Authorities,
    cancellation: &CancellationToken,
) -> Result<(), ProjectionError> {
    let native = members.root_options()?;
    let options = GroupOptions {
        native: &native,
        nwc: members.nwc_options(),
        channels: members.channels(),
    };
    let mut prefetched = Prefetched::new();
    let mut cursor: Option<LinkedMovementCursor> = None;
    let mut group: Vec<LinkedMovement> = Vec::new();
    loop {
        if cancellation.is_cancelled() {
            return Err(ProjectionError::Cancelled { artifact: None });
        }
        let (page, next) = engine
            .store
            .linked_movements_page(MovementLinkKind::PaymentHash, cursor.as_ref(), PAGE)
            .map_err(ProjectionError::SourceStorage)?;
        if page.is_empty() {
            emit(engine, members, &options, &group, sink, &mut prefetched)?;
            return Ok(());
        }
        prefetch(engine, members, &page, &mut prefetched, authorities)?;
        for movement in page {
            if group.first().is_some_and(|first| first.key != movement.key) {
                emit(engine, members, &options, &group, sink, &mut prefetched)?;
                group.clear();
            }
            group.push(movement);
        }
        cursor = next;
    }
}

#[doc = r" Journals the one group of records that settle under the payment-hash link key `key`."]
pub(super) fn project_key(
    engine: &Engine,
    members: &Members,
    options: &GroupOptions<'_>,
    key: &[u8],
    sink: &mut Sink<'_>,
    authorities: &mut Authorities,
) -> Result<(), ProjectionError> {
    let movements = engine
        .store
        .linked_movements_of(MovementLinkKind::PaymentHash, key)
        .map_err(ProjectionError::SourceStorage)?;
    let mut prefetched = Prefetched::new();
    prefetch(engine, members, &movements, &mut prefetched, authorities)?;
    emit(engine, members, options, &movements, sink, &mut prefetched)
}
