#![doc = "Runs one active source of a sync invocation through its family drive."]

use super::super::{
    lightning,
    model::{
        ConnectionSyncAction, ConnectionSyncError, ConnectionSyncFamilyDetail,
        ConnectionSyncStatus, FullPassOutcome,
    },
    native, onchain, plugin,
    prepare::{PreparedFamily, SourceDrive},
};
use super::FamilyDriveOutcome;
use crate::Engine;
use clams_storage_sqlite::Coverage;
use std::time::Instant;

#[doc = "Drives one source, then LND's chain fill, and returns the outcome with what a full resync's pass did."]
#[doc = ""]
#[doc = "The pass outcome is fixed when the family drive returns, before the chain fill, so a fill failure"]
#[doc = "after a complete pass still reports the rows the pass removed."]
pub(super) fn run_active_source(
    engine: &mut Engine,
    family: PreparedFamily,
    native: native::PreparedNative,
    drive: &mut SourceDrive<'_, '_>,
    action: ConnectionSyncAction,
) -> (FamilyDriveOutcome, Option<FullPassOutcome>) {
    let mut outcome = drive_family(engine, family, drive);
    let full_pass = (action == ConnectionSyncAction::Full).then(|| pass_outcome(&outcome));

    let after_family_stop = drive.execution().time_stop(Instant::now());
    if after_family_stop.is_some() {
        if outcome.stop.is_none() {
            outcome.stop = after_family_stop;
        }
    } else if outcome.error_code.is_none() {
        let filled = native::drive(engine, native, drive);
        apply_native_outcome(&mut outcome, &filled);
    }
    if outcome.stop.is_none() {
        outcome.stop = drive.execution().time_stop(Instant::now());
    }
    (outcome, full_pass)
}

#[doc = "Whether a full resync's family drive committed the checkpoint that finishes its pass."]
#[doc = ""]
#[doc = "A family stamps its finishing checkpoint only when its traversal reaches the end: a chain or Liquid"]
#[doc = "scan with complete coverage, every Core Lightning or LND stream traversed, or an NWC or Phoenixd"]
#[doc = "history read to its end. Its drive then completes without an error only once that checkpoint's"]
#[doc = "transaction has committed."]
fn pass_outcome(outcome: &FamilyDriveOutcome) -> FullPassOutcome {
    let finished = outcome.status == ConnectionSyncStatus::Completed
        && outcome.error_code.is_none()
        && match &outcome.family_detail {
            Some(ConnectionSyncFamilyDetail::Archive { outcome }) => {
                outcome.coverage == Coverage::Complete
            }
            Some(
                ConnectionSyncFamilyDetail::CoreLnArchive { completed, .. }
                | ConnectionSyncFamilyDetail::LndArchive { completed, .. },
            ) => *completed,
            Some(ConnectionSyncFamilyDetail::Plugin { stats, .. }) => stats.completed,
            Some(
                ConnectionSyncFamilyDetail::Nwc { .. }
                | ConnectionSyncFamilyDetail::Phoenixd { .. },
            )
            | None => true,
        };
    if finished {
        FullPassOutcome::Complete
    } else {
        FullPassOutcome::Incomplete
    }
}

fn drive_family(
    engine: &mut Engine,
    family: PreparedFamily,
    drive: &mut SourceDrive<'_, '_>,
) -> FamilyDriveOutcome {
    match family {
        PreparedFamily::ImportRequired | PreparedFamily::Unconfigured => FamilyDriveOutcome {
            authenticated_peer: None,
            status: ConnectionSyncStatus::Failed,
            family_detail: None,
            stop: None,
            error_code: Some(ConnectionSyncError::Internal),
        },
        PreparedFamily::Archive(prepared) => onchain::archive::drive(engine, *prepared, drive),
        PreparedFamily::Liquid(prepared) => onchain::liquid::drive(engine, *prepared, drive),
        PreparedFamily::Lightning(prepared) => lightning::drive(engine, *prepared, drive),
        PreparedFamily::Plugin(prepared) => plugin::drive(engine, *prepared, drive),
    }
}

fn apply_native_outcome(outcome: &mut FamilyDriveOutcome, native: &native::NativeDriveOutcome) {
    if let Some(error) = native.error_code {
        outcome.status = ConnectionSyncStatus::Failed;
        outcome.error_code = Some(error);
        return;
    }
    if let (Some(fill), Some(ConnectionSyncFamilyDetail::LndArchive { chain_fill, .. })) =
        (native.fill, outcome.family_detail.as_mut())
    {
        *chain_fill = Some(fill);
    }
}
