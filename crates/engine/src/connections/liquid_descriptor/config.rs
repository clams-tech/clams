#![doc = "Liquid descriptor connection configuration validation and settings."]

use super::{LiquidDescriptorConnectionError, LiquidDescriptorSyncStatus};
use crate::{EngineRead, connections::ConnectionDescriptor};
use clams_source::Timestamp;
use clams_storage_sqlite::api::catalogue::{
    ConnectionConfigurationRecord, ConnectionSettings, LiquidDescriptorConnectionConfiguration,
};
use clams_storage_sqlite::api::{ConnectionKind, ConnectionRecord, ConnectionState};

pub(super) fn require_liquid(
    descriptor: ConnectionDescriptor,
) -> Result<(ConnectionRecord, ConnectionConfigurationRecord), LiquidDescriptorConnectionError> {
    if descriptor.connection.kind != ConnectionKind::LiquidDescriptor {
        return Err(LiquidDescriptorConnectionError::WrongConnectionKind);
    }
    if descriptor.connection.state != ConnectionState::Active {
        return Err(LiquidDescriptorConnectionError::InactiveConnection);
    }
    let configuration = descriptor
        .configuration
        .ok_or(LiquidDescriptorConnectionError::MissingConfiguration)?;
    Ok((descriptor.connection, configuration))
}

pub(super) fn settings(
    record: &ConnectionConfigurationRecord,
) -> Result<&LiquidDescriptorConnectionConfiguration, LiquidDescriptorConnectionError> {
    match record.configuration.settings.as_ref() {
        Some(ConnectionSettings::LiquidDescriptor(settings)) => Ok(settings),
        Some(_) => Err(LiquidDescriptorConnectionError::WrongConnectionKind),
        None => Err(LiquidDescriptorConnectionError::MissingConfiguration),
    }
}

#[doc = "Reads the connection's safe archive status: the current archive revision as a run binding."]
pub(super) fn archive_status(
    read: &EngineRead<'_>,
    connection_id: clams_ledger::ConnectionId,
) -> Result<Option<LiquidDescriptorSyncStatus>, LiquidDescriptorConnectionError> {
    let Some(descriptor) = read.connection_descriptor(connection_id)? else {
        return Ok(None);
    };
    let (connection, record) = require_liquid(descriptor)?;
    settings(&record)?;
    let state = read.view().liquid_archive_state(connection_id)?;
    let archive = match state {
        Some(state) if state.tip_height.is_none() && !state.complete => {
            let has_history = !read
                .view()
                .liquid_archive_history(connection_id, None, 1)?
                .is_empty();
            has_history.then_some(state)
        }
        state => state,
    };
    let status = LiquidDescriptorSyncStatus {
        connection_generation: connection.generation,
        configuration_revision: record.revision,
        data_revision: archive.map_or(0, |state| state.data_revision),
        last_sync: archive
            .and_then(|state| state.completed_at)
            .map(|seconds| {
                let seconds =
                    i64::try_from(seconds).map_err(LiquidDescriptorConnectionError::rejected)?;
                Timestamp::new(seconds, 0).map_err(LiquidDescriptorConnectionError::rejected)
            })
            .transpose()?,
        run_id: archive.map(|state| {
            clams_storage_sqlite::api::archive::archive_run_id(
                &connection_id.to_string(),
                state.data_revision,
            )
        }),
        complete: archive.is_some_and(|state| state.complete),
    };
    Ok(Some(status))
}

pub(super) fn public_configuration(
    input: &LiquidDescriptorConnectionConfiguration,
) -> Result<LiquidDescriptorConnectionConfiguration, LiquidDescriptorConnectionError> {
    let mut members = Vec::with_capacity(input.members.len());
    for member in &input.members {
        let branches = clams_liquid_wallet::Slip77Descriptor::parse_all(&member.descriptor)?;
        for branch in branches {
            members.push(
                clams_storage_sqlite::api::catalogue::LiquidDescriptorMember {
                    descriptor: branch.public_descriptor(),
                    start: member.start,
                    end_exclusive: member.end_exclusive,
                    policy: member.policy,
                },
            );
        }
    }
    let public = LiquidDescriptorConnectionConfiguration {
        policy_asset: input.policy_asset,
        members,
        source_id: input.source_id,
    };
    public
        .check()
        .map_err(crate::connections::ConfigurationRejection::new)?;
    Ok(public)
}

pub(crate) fn viewing_members(
    public: &LiquidDescriptorConnectionConfiguration,
    bytes: &[u8],
) -> Result<Vec<clams_liquid_wallet::Slip77Descriptor>, LiquidDescriptorConnectionError> {
    let raw_members: Vec<String> =
        serde_json::from_slice(bytes).map_err(LiquidDescriptorConnectionError::rejected)?;
    let mut expanded = Vec::with_capacity(public.members.len());
    for descriptor in &raw_members {
        expanded.extend(clams_liquid_wallet::Slip77Descriptor::parse_all(
            descriptor,
        )?);
    }
    if expanded.len() != public.members.len() {
        return Err(LiquidDescriptorConnectionError::InvalidConfiguration);
    }
    for (viewing, expected) in expanded.iter().zip(&public.members) {
        if viewing.public_descriptor() != expected.descriptor {
            return Err(LiquidDescriptorConnectionError::InvalidConfiguration);
        }
    }
    Ok(expanded)
}
