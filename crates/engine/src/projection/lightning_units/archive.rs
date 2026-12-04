#![doc = r" LND and Core Lightning records read straight from the compact archive."]

use super::Sink;
use crate::Engine;
use crate::connections::archived_record::{ArchivedRecord, Decoded, Rows};
use crate::connections::lightning_csv::archive as csv;
use crate::projection::archive_materialization::{Authorities, Seen, see, see_with_authority};
use crate::projection::process::{ArchivedRecords, ProcessArchivedPlan};
use crate::projection::{CancellationToken, ProjectionError, observation_included};
use clams_source::DatasetKind;
use clams_storage_sqlite::{LN_INVOICE_ORIGIN, LN_PAYMENT_ORIGIN};
use std::collections::BTreeSet;
use std::sync::OnceLock;

fn lnd_source<'a>(
    engine: &'a Engine,
    plan: &'a ProcessArchivedPlan,
    input: &'a crate::connections::lnd::archive::ArchiveInput,
) -> crate::connections::lnd::archive::ArchiveSource<'a> {
    crate::connections::lnd::archive::ArchiveSource {
        store: &engine.store,
        binding: &input.binding,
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
        binding: &input.binding,
        connection_id: plan.connection_id,
    }
}

#[doc = r" Calls `visit` with each classified archived observation of `rows` of `dataset`, in provider-id order."]
fn visit_seen(
    engine: &Engine,
    plan: &ProcessArchivedPlan,
    dataset: DatasetKind,
    rows: Rows,
    authorities: &mut Authorities,
    mut visit: impl FnMut(Seen) -> Result<(), ProjectionError>,
) -> Result<(), ProjectionError> {
    let decoder_version = plan.options.decoder_version;
    let key = (plan.connection_id, dataset);
    let cached = authorities.get(&key).cloned();
    let computed = OnceLock::<Option<String>>::new();
    let classify = |record: ArchivedRecord, decoded: Decoded| -> Result<Seen, ProjectionError> {
        if !observation_included(&record, &plan.options)? {
            return Ok(Seen::none());
        }
        let authority = resolve_authority(&record, cached.as_ref(), &computed)?;
        see_with_authority(&record, decoded, &plan.options, authority)
    };
    let result = match &plan.archive {
        ArchivedRecords::LightningCsv => csv::visit(engine, plan, dataset, rows, |record, dec| {
            let seen = observe(plan, &record, dec, authorities)?;
            visit(seen)
        }),
        ArchivedRecords::Lnd(input) => {
            crate::connections::lnd::archive::visit_archived_records_map(
                &lnd_source(engine, plan, input),
                dataset,
                decoder_version,
                rows,
                classify,
                visit,
            )
        }
        ArchivedRecords::CoreLn(input) => {
            crate::connections::core_ln::archive::visit_archived_records_map(
                &core_source(engine, plan, input),
                dataset,
                decoder_version,
                rows,
                classify,
                visit,
            )
        }
    };
    if let Some(found) = computed.into_inner() {
        authorities.insert(key, found);
    }
    result
}

fn resolve_authority<'a>(
    record: &ArchivedRecord,
    cached: Option<&'a Option<String>>,
    computed: &'a OnceLock<Option<String>>,
) -> Result<Option<&'a str>, ProjectionError> {
    if let Some(found) = cached {
        return Ok(found.as_deref());
    }
    if let Some(found) = computed.get() {
        return Ok(found.as_deref());
    }
    let found = crate::projection::archived_issue::source_authority(record)?;
    Ok(computed.get_or_init(|| found).as_deref())
}

fn seen_archived_many(
    engine: &Engine,
    plan: &ProcessArchivedPlan,
    dataset: DatasetKind,
    provider_ids: &[Vec<u8>],
    authorities: &mut Authorities,
) -> Result<Vec<Seen>, ProjectionError> {
    let decoder_version = plan.options.decoder_version;
    let key = (plan.connection_id, dataset);
    let cached = authorities.get(&key).cloned();
    let computed = OnceLock::<Option<String>>::new();
    let classify = |record: ArchivedRecord, decoded: Decoded| -> Result<Seen, ProjectionError> {
        if !observation_included(&record, &plan.options)? {
            return Ok(Seen::none());
        }
        let authority = resolve_authority(&record, cached.as_ref(), &computed)?;
        see_with_authority(&record, decoded, &plan.options, authority)
    };
    let items = match &plan.archive {
        ArchivedRecords::LightningCsv => {
            return csv::records(engine, plan, dataset, provider_ids)?
                .into_iter()
                .map(|found| match found {
                    Some((record, decoded)) => observe(plan, &record, decoded, authorities),
                    None => Ok(Seen::none()),
                })
                .collect();
        }
        ArchivedRecords::Lnd(input) => crate::connections::lnd::archive::archived_records_map(
            &lnd_source(engine, plan, input),
            dataset,
            provider_ids,
            decoder_version,
            classify,
        )?,
        ArchivedRecords::CoreLn(input) => {
            crate::connections::core_ln::archive::archived_records_map(
                &core_source(engine, plan, input),
                dataset,
                provider_ids,
                decoder_version,
                classify,
            )?
        }
    };
    if let Some(found) = computed.into_inner() {
        authorities.insert(key, found);
    }
    Ok(items
        .into_iter()
        .map(|found| found.unwrap_or_else(Seen::none))
        .collect())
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
        visit_seen(
            engine,
            plan,
            *dataset,
            Rows::Unlinked,
            authorities,
            |seen| {
                if cancellation.is_cancelled() {
                    return Err(ProjectionError::Cancelled { artifact: None });
                }
                seen.projection.map_or(Ok(()), |projection| {
                    sink.projection(plan.connection_id, projection)
                })
            },
        )?;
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
    seen_archived_many(engine, plan, dataset, provider_ids, authorities)
}
