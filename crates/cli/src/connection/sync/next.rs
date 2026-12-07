#![doc = r" Executable recovery and follow-up `next_command` recommendations for sync rows."]

use clams_engine::connections::{
    ConnectionSyncError, ConnectionSyncFamilyDetail, ConnectionSyncRow, ConnectionSyncStatus,
    SyncRequestReason, SyncStop,
};
use clams_ledger::ConnectionId;

#[doc = r" Executable recovery or follow-up command for one sync row, if any."]
pub(in crate::connection) fn row_next_command(
    row: &ConnectionSyncRow,
    override_stop: Option<SyncStop>,
) -> Option<String> {
    let id = row.connection_id;
    let stop = row.stop.or(override_stop);
    match row.status {
        ConnectionSyncStatus::Unconfigured => Some(format!("clams connection update {id} --help")),
        ConnectionSyncStatus::ImportRequired => {
            Some(format!("clams connection import {id} --help"))
        }
        ConnectionSyncStatus::Limited | ConnectionSyncStatus::AdvancedPartial
            if stop != Some(SyncStop::Cancelled) && row.error_code.is_none() =>
        {
            Some(format!("clams connection sync {id}"))
        }
        ConnectionSyncStatus::NotAttempted
            if stop.is_some() && stop != Some(SyncStop::Cancelled) && row.error_code.is_none() =>
        {
            Some(format!("clams connection sync {id}"))
        }
        ConnectionSyncStatus::Failed => Some(failed_row_next_command(row)),
        ConnectionSyncStatus::NeedsReview => Some("clams journals process".to_owned()),
        ConnectionSyncStatus::Completed
        | ConnectionSyncStatus::Limited
        | ConnectionSyncStatus::AdvancedPartial
        | ConnectionSyncStatus::NotAttempted
        | _ => None,
    }
}

fn failed_row_next_command(row: &ConnectionSyncRow) -> String {
    let id = row.connection_id;
    if plugin_failure(row).is_some_and(|text| text.contains("authorize")) {
        return format!("clams connection authorize {id}");
    }
    match row.error_code {
        Some(ConnectionSyncError::InvalidRequest(SyncRequestReason::LiquidViewingMissing)) => {
            format!("clams connection update {id} --descriptor-file <FILE>")
        }
        Some(ConnectionSyncError::InvalidRequest(SyncRequestReason::LiquidPolicyAssetUnknown)) => {
            format!("clams connection update {id} --policy-asset <ASSET_ID>")
        }
        Some(
            ConnectionSyncError::RuntimeAccessRequired
            | ConnectionSyncError::CredentialAuthority(_)
            | ConnectionSyncError::InvalidRequest(_)
            | ConnectionSyncError::InvalidMaterial
            | ConnectionSyncError::InvalidConfiguration,
        ) => format!("clams connection update {id} --help"),
        Some(ConnectionSyncError::ChainChanged) => format!("clams connection sync {id} --full"),
        _ => format!("clams connection get {id}"),
    }
}

#[doc = r" The next command a user or agent should run after this sync outcome."]
pub(in crate::connection) fn next_command(
    rows: &[ConnectionSyncRow],
    selected_single: Option<ConnectionId>,
    override_stop: Option<SyncStop>,
) -> Option<String> {
    let needs_resume = rows.iter().any(|row| {
        let stop = row.stop.or(override_stop);
        stop != Some(SyncStop::Cancelled)
            && row.error_code.is_none()
            && (matches!(
                row.status,
                ConnectionSyncStatus::Limited | ConnectionSyncStatus::AdvancedPartial
            ) || (row.status == ConnectionSyncStatus::NotAttempted && stop.is_some()))
    });
    if needs_resume {
        return Some(match selected_single {
            Some(id) => format!("clams connection sync {id}"),
            None => "clams connection sync".to_owned(),
        });
    }
    if rows.iter().any(|row| reached_provider(row.status)) {
        return Some("clams journals process".to_owned());
    }
    rows.iter()
        .find_map(|row| row_next_command(row, override_stop))
}

#[doc = r" Whether a row's sync contacted its provider and so may have archived new facts."]
const fn reached_provider(status: ConnectionSyncStatus) -> bool {
    matches!(
        status,
        ConnectionSyncStatus::Completed
            | ConnectionSyncStatus::AdvancedPartial
            | ConnectionSyncStatus::NeedsReview
            | ConnectionSyncStatus::Limited
    )
}

#[doc = r" The redacted failure text a plugin connection's row carries."]
pub(super) fn plugin_failure(row: &ConnectionSyncRow) -> Option<&str> {
    let Some(ConnectionSyncFamilyDetail::Plugin { failure, .. }) = row.family_detail.as_ref()
    else {
        return None;
    };
    failure.as_deref()
}
