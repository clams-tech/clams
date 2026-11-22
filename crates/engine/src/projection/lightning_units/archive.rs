#![doc = r" LND and Core Lightning records read straight from the compact archive."]

use super::Sink;
use crate::Engine;
use crate::connections::archived_record::{ArchivedRecord, Decoded, Rows};
use crate::connections::lightning_csv::archive as csv;
use crate::projection::archive_materialization::{Authorities, Seen, see};
use crate::projection::process::{ArchivedRecords, ProcessArchivedPlan};
use crate::projection::{CancellationToken, ProjectionError, observation_included};
use clams_source::DatasetKind;
use clams_storage_sqlite::{LN_INVOICE_ORIGIN, LN_PAYMENT_ORIGIN};
use std::collections::BTreeSet;

fn lnd_source<'a>(
    engine: &'a Engine,
    plan: &'a ProcessArchivedPlan,
    input: &'a crate::connections::lnd::archive::ArchiveInput,
) -> crate::connections::lnd::archive::ArchiveSource<'a> {
    crate::connections::lnd::archive::ArchiveSource {
        store: &engine.store,
        settings: &input.settings,
        connection_id: plan.connection_id,
    }
}

fn core_source<'a>(
    engine: &'a Engine,
    plan: &'a ProcessArchivedPlan,
    input: &'a crate::connections::core_ln::archive::ArchiveInput,
) -> crate::connections::core_ln::archive::ArchiveSource<'a> {
    crate::connections::core_ln::archive::ArchiveSource {
        store: &engine.store,
        settings: &input.settings,
        connection_id: plan.connection_id,
    }
}

#[doc = r" Calls `visit` once per archived record of `rows` of `dataset`, in provider-id order."]
fn visit(
    engine: &Engine,
    plan: &ProcessArchivedPlan,
    dataset: DatasetKind,
    rows: Rows,
    visit: impl FnMut(ArchivedRecord, Decoded) -> Result<(), ProjectionError>,
) -> Result<(), ProjectionError> {
    let decoder_version = plan.options.decoder_version;
    match &plan.archive {
        ArchivedRecords::LightningCsv => csv::visit(engine, plan, dataset, rows, visit),
        ArchivedRecords::Lnd(input) => crate::connections::lnd::archive::visit_archived_records(
            &lnd_source(engine, plan, input),
            dataset,
            decoder_version,
            rows,
            visit,
        ),
        ArchivedRecords::CoreLn(input) => {
            crate::connections::core_ln::archive::visit_archived_records(
                &core_source(engine, plan, input),
                dataset,
                decoder_version,
                rows,
                visit,
            )
        }
    }
}

fn archived_many(
    engine: &Engine,
    plan: &ProcessArchivedPlan,
    dataset: DatasetKind,
    provider_ids: &[Vec<u8>],
) -> Result<Vec<Option<(ArchivedRecord, Decoded)>>, ProjectionError> {
    let decoder_version = plan.options.decoder_version;
    match &plan.archive {
        ArchivedRecords::LightningCsv => csv::records(engine, plan, dataset, provider_ids),
        ArchivedRecords::Lnd(input) => crate::connections::lnd::archive::archived_records(
            &lnd_source(engine, plan, input),
            dataset,
            provider_ids,
            decoder_version,
        ),
        ArchivedRecords::CoreLn(input) => crate::connections::core_ln::archive::archived_records(
            &core_source(engine, plan, input),
            dataset,
            provider_ids,
            decoder_version,
        ),
    }
}

fn dataset_count(
    engine: &Engine,
    plan: &ProcessArchivedPlan,
    dataset: DatasetKind,
) -> Result<u64, ProjectionError> {
    match &plan.archive {
        ArchivedRecords::LightningCsv => csv::count(engine, plan.connection_id, dataset),
        ArchivedRecords::Lnd(input) => crate::connections::lnd::archive::record_count(
            &lnd_source(engine, plan, input),
            dataset,
        ),
        ArchivedRecords::CoreLn(input) => crate::connections::core_ln::archive::record_count(
            &core_source(engine, plan, input),
            dataset,
        ),
    }
}

#[doc = "Whether a dataset directly posts Lightning settlement activity."]
#[doc = "Channel rows and movements supply evidence to the transaction or settlement that uses them."]
const fn is_owned(dataset: DatasetKind) -> bool {
    !matches!(
        dataset,
        DatasetKind::Channels | DatasetKind::ChannelMovements | DatasetKind::ChainMovements
    )
}

fn observe(
    plan: &ProcessArchivedPlan,
    record: &ArchivedRecord,
    decoded: Decoded,
    authorities: &mut Authorities,
) -> Result<Seen, ProjectionError> {
    if !observation_included(record, &plan.options)? {
        return Ok(Seen::none());
    }
    see(record, decoded, &plan.options, authorities)
}

#[doc = r" The origin code of the movements of a dataset whose records can settle under a payment hash."]
const fn hashed_origin(dataset: DatasetKind) -> Option<u32> {
    match dataset {
        DatasetKind::Invoices => Some(LN_INVOICE_ORIGIN),
        DatasetKind::Payments => Some(LN_PAYMENT_ORIGIN),
        DatasetKind::Forwards
        | DatasetKind::Channels
        | DatasetKind::OpenChannels
        | DatasetKind::ClosedChannels
        | DatasetKind::Transactions
        | DatasetKind::ChannelMovements
        | DatasetKind::ChainMovements => None,
    }
}

#[doc = r" How many records the connection's archive holds across the datasets its profile reads."]
pub(super) fn record_count(
    engine: &Engine,
    plan: &ProcessArchivedPlan,
) -> Result<u64, ProjectionError> {
    let mut observations = 0_u64;
    for dataset in plan.binding.profile.datasets() {
        observations = observations
            .checked_add(dataset_count(engine, plan, *dataset)?)
            .ok_or(ProjectionError::InvalidRequest(
                "archived observation count overflow",
            ))?;
    }
    Ok(observations)
}

#[doc = r" Journals and issues every archived observation that settles alone. Records whose movement exposes a"]
#[doc = r" payment-hash key settle in their group, and movement datasets are never owned records."]
pub(super) fn project_alone(
    engine: &Engine,
    plan: &ProcessArchivedPlan,
    sink: &mut Sink<'_>,
    authorities: &mut Authorities,
    cancellation: &CancellationToken,
) -> Result<(), ProjectionError> {
    for dataset in plan.binding.profile.datasets() {
        if !is_owned(*dataset) {
            continue;
        }
        visit(engine, plan, *dataset, Rows::Unlinked, |record, decoded| {
            if cancellation.is_cancelled() {
                return Err(ProjectionError::Cancelled { artifact: None });
            }
            let seen = observe(plan, &record, decoded, authorities)?;
            seen.projection.map_or(Ok(()), |projection| {
                sink.projection(plan.connection_id, projection)
            })
        })?;
    }
    Ok(())
}

#[doc = r" Journals and issues the archived records with these provider ids that settle alone; adds the"]
#[doc = r" payment-hash keys of those whose movement exposes them to `keys` for their group to read them. Each"]
#[doc = r" dataset reads and decodes its records in one batch, in `provider_ids` order."]
pub(super) fn project_records(
    engine: &Engine,
    plan: &ProcessArchivedPlan,
    provider_ids: &[&[u8]],
    sink: &mut Sink<'_>,
    authorities: &mut Authorities,
    keys: &mut BTreeSet<Vec<u8>>,
) -> Result<(), ProjectionError> {
    for dataset in plan.binding.profile.datasets() {
        if !is_owned(*dataset) {
            continue;
        }
        let mut alone = Vec::with_capacity(provider_ids.len());
        for provider_id in provider_ids {
            let found = match hashed_origin(*dataset) {
                Some(origin) => engine
                    .store
                    .payment_hash_keys_of(plan.connection_id, origin, provider_id)
                    .map_err(ProjectionError::SourceStorage)?,
                None => Vec::new(),
            };
            if found.is_empty() {
                alone.push(provider_id.to_vec());
            } else {
                keys.extend(found);
            }
        }
        if alone.is_empty() {
            continue;
        }
        for seen in seen_many(engine, plan, *dataset, &alone, authorities)? {
            if let Some(projection) = seen.projection {
                sink.projection(plan.connection_id, projection)?;
            }
        }
    }
    Ok(())
}

#[doc = r" What each archived invoice or payment with these provider ids yields when its hash group reads it,"]
#[doc = r" in input order. The records decode in parallel."]
pub(super) fn seen_many(
    engine: &Engine,
    plan: &ProcessArchivedPlan,
    dataset: DatasetKind,
    provider_ids: &[Vec<u8>],
    authorities: &mut Authorities,
) -> Result<Vec<Seen>, ProjectionError> {
    archived_many(engine, plan, dataset, provider_ids)?
        .into_iter()
        .map(|found| match found {
            Some((record, decoded)) => observe(plan, &record, decoded, authorities),
            None => Ok(Seen::none()),
        })
        .collect()
}
