#![doc = "Archive sync plan of an Address connection backed by Electrum, Esplora or Bitcoin Core."]

use super::{
    AddressConnectionError,
    config::{address_settings, normalize, require_address},
};
use crate::{
    EngineRead,
    connections::{
        ConnectionDescriptor,
        chain_sync::{ArchivePlan, ChainPlan, MemberSpec, ScriptSource},
        onchain_source::resolve_onchain_source,
    },
};

#[doc = "Resolves the archive sync plan of the connection."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Fails when the connection, its settings or its source cannot be resolved."]
pub(in crate::connections) fn archive_address(
    read: &EngineRead<'_>,
    descriptor: &ConnectionDescriptor,
) -> Result<ArchivePlan, AddressConnectionError> {
    let (_, configuration) = require_address(descriptor.clone())?;
    let settings = address_settings(&configuration.configuration)?;
    let source = resolve_onchain_source(read, settings.source_id)?;
    let (canonical, scripts, _) = normalize(settings)?;
    let end = u32::try_from(scripts.len()).map_err(AddressConnectionError::rejected)?;
    Ok(ArchivePlan {
        source,
        plan: ChainPlan {
            network: canonical.network,
            members: vec![MemberSpec {
                start: 0,
                member: 0,
                gap_limit: None,
                end,
            }],
            source: ScriptSource::Fixed(
                scripts
                    .iter()
                    .map(|script| script.script.as_bytes().to_vec())
                    .collect(),
            ),
        },
    })
}
