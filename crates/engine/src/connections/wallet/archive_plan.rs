#![doc = "Archive sync plan of an xpub or descriptor connection backed by Electrum, Esplora or Bitcoin Core."]

use super::{
    config::{require_canonical_settings, require_wallet},
    error::WalletConnectionError,
    provider::wallet_source,
};
use crate::{
    EngineRead,
    connections::{
        ConnectionDescriptor,
        chain_sync::{ArchivePlan, ChainPlan, MemberSpec, ScriptSource},
    },
};

#[doc = "Resolves the archive sync plan of the connection."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Fails when the connection, its settings or its source cannot be resolved."]
pub(in crate::connections) fn archive_wallet(
    read: &EngineRead<'_>,
    descriptor: &ConnectionDescriptor,
) -> Result<ArchivePlan, WalletConnectionError> {
    let (_, configuration) = require_wallet(descriptor.clone())?;
    let wallet = require_canonical_settings(&configuration.configuration)?;
    let source = wallet_source(read, &wallet)?;
    let members = wallet
        .members
        .iter()
        .enumerate()
        .map(|(ordinal, member)| {
            Ok(MemberSpec {
                start: member.discovery_target.range().start(),
                member: u32::try_from(ordinal)?,
                gap_limit: member
                    .discovery_target
                    .gap_limit()
                    .map(clams_bitcoin_wallet::discovery::GapLimit::get),
                end: member.discovery_target.range().end(),
            })
        })
        .collect::<Result<Vec<_>, std::num::TryFromIntError>>()?;
    Ok(ArchivePlan {
        source,
        plan: ChainPlan {
            network: wallet.network,
            members,
            source: ScriptSource::Derived(
                wallet
                    .members
                    .into_iter()
                    .map(|member| member.member)
                    .collect(),
            ),
        },
    })
}
