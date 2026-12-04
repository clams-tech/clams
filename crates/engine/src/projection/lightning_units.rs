#![doc = r" Plans the Lightning, NWC and Phoenixd archive into journals and stable issues, one payment-hash group or one record at a time."]

mod archive;
mod groups;
mod issues;
mod keyed;
mod members;
mod nwc;
mod phoenixd;

use super::archive_materialization::{Authorities, Seen};
use super::{ArchivedLightningProjection, CancellationToken, ProjectionError, PushJournal};
use clams_journal::artifact::{DirtyUnits, UnitIssue};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::{
    MovementLinkKind, PaymentHashKeyFormat, PaymentHashKeys, UNIT_KIND_LIGHTNING_HASH,
    UNIT_KIND_LIGHTNING_RECORD,
};
use std::collections::{BTreeSet, HashMap};

pub(super) use issues::{Issues, Unit};
pub(super) use members::{Family, Members};

pub(super) fn seen_by_ids<R>(
    provider_ids: &[Vec<u8>],
    batch_limit: usize,
    mut fetch_batch: impl FnMut(&[&[u8]]) -> Result<Vec<R>, StorageError>,
    row_id: impl Fn(&R) -> &[u8],
    mut map_row: impl FnMut(&R) -> Result<Seen, ProjectionError>,
) -> Result<Vec<Seen>, ProjectionError> {
    if provider_ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut rows_by_id = HashMap::with_capacity(provider_ids.len());
    let refs: Vec<&[u8]> = provider_ids.iter().map(Vec::as_slice).collect();
    for chunk in refs.chunks(batch_limit.max(1)) {
        for row in fetch_batch(chunk).map_err(ProjectionError::SourceStorage)? {
            rows_by_id.insert(row_id(&row).to_vec(), row);
        }
    }
    let mut out = Vec::with_capacity(provider_ids.len());
    for id in provider_ids {
        match rows_by_id.get(id) {
            Some(row) => out.push(map_row(row)?),
            None => out.push(Seen::none()),
        }
    }
    Ok(out)
}

#[doc = r" Where the journals and issues of one planning run go."]
pub(super) struct Sink<'a> {
    pub(super) journals: &'a mut PushJournal<'a>,
    pub(super) issues: &'a mut Issues,
}

impl Sink<'_> {
    fn issue(
        &mut self,
        connection: ConnectionId,
        issue: &super::ArchivedJournalIssue,
    ) -> Result<(), ProjectionError> {
        self.issues.push(
            &Unit::Record {
                observation_id: &issue.observation_id,
            },
            connection,
            issue,
        )
    }

    fn projection(
        &mut self,
        connection: ConnectionId,
        projection: ArchivedLightningProjection,
    ) -> Result<(), ProjectionError> {
        for journal in projection.journals {
            (self.journals)(journal, None)?;
        }
        for issue in &projection.issues {
            self.issue(connection, issue)?;
        }
        Ok(())
    }
}

#[doc = r" The result of planning every Lightning connection."]
pub(super) struct Planned {
    pub(super) issues: Vec<UnitIssue>,
    #[doc = r" The hash-group units planning redid; empty when it redid every unit."]
    pub(super) hash_units: Vec<(i64, Vec<u8>)>,
}

#[doc = r" How many records a connection's archive holds across the datasets its profile reads."]
pub(super) fn archive_records(
    engine: &crate::Engine,
    plan: &super::process::ProcessArchivedPlan,
) -> Result<u64, ProjectionError> {
    archive::record_count(engine, plan)
}

fn project_all(
    engine: &crate::Engine,
    members: &Members,
    sink: &mut Sink<'_>,
    authorities: &mut Authorities,
    cancellation: &CancellationToken,
) -> Result<(), ProjectionError> {
    groups::project_groups(engine, members, sink, authorities, cancellation)?;
    for member in members.iter() {
        match &member.family {
            Family::Archive(plan) => {
                archive::project_alone(engine, plan, sink, authorities, cancellation)?;
            }
            Family::Nwc(policy) => nwc::project_alone(engine, member.connection_id, policy, sink)?,
            Family::Phoenixd => phoenixd::project_alone(engine, member.connection_id, sink)?,
        }
    }
    Ok(())
}

#[doc = r" The units a keyed run redid: `dirty` and the group unit of every partition under each link key it read."]
fn redone(
    members: &Members,
    dirty: &DirtyUnits,
    keys: &BTreeSet<Vec<u8>>,
    previous: &[(u32, Vec<u8>)],
) -> DirtyUnits {
    let mut redone = DirtyUnits {
        units: dirty.units.clone(),
        ..DirtyUnits::default()
    };
    let previous = previous
        .iter()
        .filter(|(kind, _)| *kind == MovementLinkKind::PaymentHash.code())
        .map(|(_, key)| key);
    for key in keys.iter().chain(previous) {
        for partition in members.partition_keys() {
            redone.units.insert(
                Unit::Hash {
                    partition,
                    correlation: key,
                }
                .identity(),
            );
        }
    }
    redone
}

#[doc = r" Journals every payment-hash group, then every record that settles alone, into `journals`; with a"]
#[doc = r" `dirty` set, only the records of that set and the groups they belong to."]
#[doc = r""]
#[doc = r" Records that share a payment hash across the connections of one network and asset are"]
#[doc = r" read through the `PaymentHash` link keys of the prepared movements, one group at a time."]
pub(super) fn plan(
    engine: &crate::Engine,
    members: &Members,
    journals: &mut PushJournal<'_>,
    dirty: Option<&DirtyUnits>,
    previous: &[(u32, Vec<u8>)],
    cancellation: &CancellationToken,
) -> Result<Planned, ProjectionError> {
    let mut issues = Issues::default();
    let mut sink = Sink {
        journals,
        issues: &mut issues,
    };
    let mut authorities = Authorities::new();
    let redone = match dirty {
        None => {
            project_all(engine, members, &mut sink, &mut authorities, cancellation)?;
            None
        }
        Some(dirty) => {
            let keys = keyed::project_keyed(
                engine,
                members,
                dirty
                    .units
                    .iter()
                    .filter(|(kind, _)| *kind == UNIT_KIND_LIGHTNING_RECORD)
                    .map(|(_, unit)| unit.as_slice()),
                &mut sink,
                &mut authorities,
                cancellation,
            )?;
            Some(redone(members, dirty, &keys, previous))
        }
    };
    Ok(Planned {
        issues: issues.into_issues(),
        hash_units: redone.map_or_else(Vec::new, |redone| {
            redone
                .units
                .into_iter()
                .filter(|(kind, _)| *kind == UNIT_KIND_LIGHTNING_HASH)
                .collect()
        }),
    })
}

#[doc = r" Writer arguments for payment-hash link keys over `overrides`."]
pub(crate) fn hash_keys(
    overrides: &[clams_storage_sqlite::RecordKeyOverride],
) -> PaymentHashKeys<'_> {
    PaymentHashKeys {
        format: PaymentHashKeyFormat::PrefixedLowerHex(
            clams_journal::lightning::SettlementCorrelation::PAYMENT_HASH_PREFIX,
        ),
        overrides,
    }
}

#[doc = r" Link keys of the connection's settled AMP invoices stamped after `revision`, whose correlation is"]
#[doc = r" their AMP set rather than their payment hash."]
pub(crate) fn invoice_key_overrides(
    engine: &crate::Engine,
    connection_id: clams_ledger::ConnectionId,
    revision: u64,
) -> Result<Vec<clams_storage_sqlite::RecordKeyOverride>, ProjectionError> {
    let invoices = engine
        .store
        .amp_invoices(connection_id, revision)
        .map_err(ProjectionError::SourceStorage)?;
    Ok(invoices
        .into_iter()
        .map(|invoice| clams_storage_sqlite::RecordKeyOverride {
            origin: clams_storage_sqlite::LN_INVOICE_ORIGIN,
            provider_id: invoice.provider_id,
            key: super::lightning::amp_correlation(invoice.set_id, invoice.payment_address)
                .to_string()
                .into_bytes(),
        })
        .collect())
}
