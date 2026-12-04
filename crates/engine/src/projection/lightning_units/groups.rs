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

const PAGE: usize = 16_384;

#[doc = r" What the archived records of a run of linked movements yield, read and decoded in bulk ahead of"]
#[doc = r" their groups and taken out as each group is emitted."]
type Prefetched = HashMap<(ConnectionId, u32, Vec<u8>), Seen>;

enum PrefetchKind {
    Archive(DatasetKind),
    Nwc,
    Phoenixd,
}

type Wanted<'a> = (&'a Member, PrefetchKind, Vec<Vec<u8>>);

fn archive_dataset(origin_kind: u32) -> Option<DatasetKind> {
    match origin_kind {
        LN_INVOICE_ORIGIN => Some(DatasetKind::Invoices),
        LN_PAYMENT_ORIGIN => Some(DatasetKind::Payments),
        _ => None,
    }
}

fn wants_prefetch(family: &Family, origin_kind: u32) -> Option<PrefetchKind> {
    match (family, origin_kind) {
        (Family::Archive(_), _) => archive_dataset(origin_kind).map(PrefetchKind::Archive),
        (Family::Nwc(_), NWC_TRANSACTION_ORIGIN) => Some(PrefetchKind::Nwc),
        (Family::Phoenixd, PHOENIXD_PAYMENT_ORIGIN) => Some(PrefetchKind::Phoenixd),
        (Family::Nwc(_) | Family::Phoenixd, _) => None,
    }
}

#[doc = r" Reads and decodes the archived invoices, payments, NWC transactions and Phoenixd payments"]
#[doc = r" among `movements` in bulk."]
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
            && let Some(kind) = wants_prefetch(&member.family, movement.origin_kind)
        {
            wanted
                .entry((movement.connection_id, movement.origin_kind))
                .or_insert_with(|| (member, kind, Vec::new()))
                .2
                .push(movement.origin_id.clone());
        }
    }
    for ((connection, origin_kind), (member, kind, ids)) in wanted {
        let seen = match (&member.family, kind) {
            (Family::Archive(plan), PrefetchKind::Archive(dataset)) => {
                archive::seen_many(engine, plan, dataset, &ids, authorities)?
            }
            (Family::Nwc(policy), PrefetchKind::Nwc) => {
                nwc::seen_many(engine, connection, policy, &ids)?
            }
            (Family::Phoenixd, PrefetchKind::Phoenixd) => {
                phoenixd::seen_many(engine, connection, &ids)?
            }
            _ => continue,
        };
        for (id, seen) in ids.into_iter().zip(seen) {
            prefetched.insert((connection, origin_kind, id), seen);
        }
    }
    Ok(())
}

fn load(member: &Member, movement: &LinkedMovement, prefetched: &mut Prefetched) -> Seen {
    match (&member.family, movement.origin_kind) {
        (Family::Archive(_), LN_INVOICE_ORIGIN | LN_PAYMENT_ORIGIN)
        | (Family::Nwc(_), NWC_TRANSACTION_ORIGIN)
        | (Family::Phoenixd, PHOENIXD_PAYMENT_ORIGIN) => prefetched
            .remove(&(
                movement.connection_id,
                movement.origin_kind,
                movement.origin_id.clone(),
            ))
            .unwrap_or_else(Seen::none),
        (Family::Archive(_) | Family::Nwc(_) | Family::Phoenixd, _) => Seen::none(),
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

struct PreparedGroup<'a> {
    correlation: String,
    loaded: Loaded<'a>,
}

type PlannedJournal = (clams_journal::JournalEnvelope, Option<(i64, Vec<u8>)>);

struct PlannedGroup {
    journals: Vec<PlannedJournal>,
    issues: super::Issues,
}

fn prepare_group<'a>(
    members: &'a Members,
    movements: &[LinkedMovement],
    prefetched: &mut Prefetched,
) -> Result<Option<PreparedGroup<'a>>, ProjectionError> {
    let Some(first) = movements.first() else {
        return Ok(None);
    };
    let correlation = String::from_utf8(first.key.clone()).map_err(
        ProjectionError::invalid_because("a payment-hash link key is not text"),
    )?;
    let mut loaded: Loaded<'a> = Vec::with_capacity(movements.len());
    for movement in movements {
        if let Some(member) = members.of(movement.connection_id) {
            loaded.push((member, load(member, movement, prefetched)));
        }
    }
    Ok(Some(PreparedGroup {
        correlation,
        loaded,
    }))
}

fn emit_prepared(
    prepared: PreparedGroup<'_>,
    options: &GroupOptions<'_>,
    sink: &mut Sink<'_>,
) -> Result<(), ProjectionError> {
    let PreparedGroup {
        correlation,
        mut loaded,
    } = prepared;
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

fn plan_prepared(
    prepared: PreparedGroup<'_>,
    options: &GroupOptions<'_>,
) -> Result<PlannedGroup, ProjectionError> {
    let mut journals = Vec::new();
    let mut push = |envelope: clams_journal::JournalEnvelope, unit: Option<(i64, Vec<u8>)>| {
        journals.push((envelope, unit));
        Ok(())
    };
    let mut issues = super::Issues::default();
    let mut local = Sink {
        journals: &mut push,
        issues: &mut issues,
    };
    emit_prepared(prepared, options, &mut local)?;
    Ok(PlannedGroup { journals, issues })
}

fn emit_batch(
    options: &GroupOptions<'_>,
    batch: Vec<PreparedGroup<'_>>,
    sink: &mut Sink<'_>,
) -> Result<(), ProjectionError> {
    if batch.len() <= 1 {
        for prepared in batch {
            emit_prepared(prepared, options, sink)?;
        }
        return Ok(());
    }
    let planned = crate::connections::archived_record::par_map_in_order(batch, |prepared| {
        plan_prepared(prepared, options)
    });
    for result in planned {
        let group = result?;
        for (journal, unit) in group.journals {
            (sink.journals)(journal, unit)?;
        }
        sink.issues.extend_from(group.issues)?;
    }
    Ok(())
}

fn emit(
    members: &Members,
    options: &GroupOptions<'_>,
    movements: &[LinkedMovement],
    sink: &mut Sink<'_>,
    prefetched: &mut Prefetched,
) -> Result<(), ProjectionError> {
    if let Some(prepared) = prepare_group(members, movements, prefetched)? {
        emit_prepared(prepared, options, sink)?;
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
            emit(members, &options, &group, sink, &mut prefetched)?;
            return Ok(());
        }
        prefetch(engine, members, &page, &mut prefetched, authorities)?;
        let mut ready = Vec::new();
        for movement in page {
            if group.first().is_some_and(|first| first.key != movement.key) {
                if let Some(prepared) = prepare_group(members, &group, &mut prefetched)? {
                    ready.push(prepared);
                }
                group.clear();
            }
            group.push(movement);
        }
        emit_batch(&options, ready, sink)?;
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
    emit(members, options, &movements, sink, &mut prefetched)
}
