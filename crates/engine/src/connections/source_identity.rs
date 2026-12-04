#![doc = r" Rejects wallet or address settings that watch a script another connection watches."]

use crate::EngineRead;
use clams_bitcoin_wallet::definition::{WalletMember, WatchKind};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::QuotedText;
use clams_storage_sqlite::api::catalogue::{
    ConnectionSettings, WatchedSource, WatchedSourceKind, WatchedSources,
};
use clams_storage_sqlite::api::{ConnectionKind, StorageError};
use std::fmt;

#[doc = r" Another connection already watches some of the scripts being configured."]
#[doc = r""]
#[doc = r" The message names the owning connection by label and identity and never repeats"]
#[doc = r" descriptors, extended public keys, or addresses."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceIdentityConflict {
    kind: IdentityKind,
    owner: ConnectionId,
    owner_label: Option<String>,
}

impl SourceIdentityConflict {
    #[doc = r" The connection kind whose settings were rejected."]
    #[must_use]
    pub const fn kind(&self) -> ConnectionKind {
        match self.kind {
            IdentityKind::Xpub => ConnectionKind::XPub,
            IdentityKind::Descriptor => ConnectionKind::Descriptor,
            IdentityKind::Address => ConnectionKind::Address,
        }
    }

    #[doc = r" The connection that already watches an overlapping script."]
    #[must_use]
    pub const fn owner(&self) -> ConnectionId {
        self.owner
    }

    #[doc = r" The owning connection's label, when its configuration is still retained."]
    #[must_use]
    pub fn owner_label(&self) -> Option<&str> {
        self.owner_label.as_deref()
    }
}

impl fmt::Display for SourceIdentityConflict {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let noun = match self.kind {
            IdentityKind::Xpub => "extended public keys",
            IdentityKind::Descriptor => "descriptors",
            IdentityKind::Address => "addresses",
        };
        write!(
            formatter,
            "these {noun} overlap scripts already watched by "
        )?;
        match &self.owner_label {
            Some(label) => write!(formatter, "\"{}\" ({})", QuotedText(label), self.owner),
            None => write!(formatter, "connection {}", self.owner),
        }
    }
}

impl std::error::Error for SourceIdentityConflict {}

#[doc = r" Settings kinds whose wallet definitions or addresses one connection owns exclusively."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum IdentityKind {
    Xpub,
    Descriptor,
    Address,
}

const fn identity_kind(settings: &ConnectionSettings) -> Option<IdentityKind> {
    match settings {
        ConnectionSettings::BitcoinXpub(_) => Some(IdentityKind::Xpub),
        ConnectionSettings::BitcoinDescriptor(_) => Some(IdentityKind::Descriptor),
        ConnectionSettings::BitcoinAddress(_) => Some(IdentityKind::Address),
        ConnectionSettings::Nwc(_)
        | ConnectionSettings::CoreLn(_)
        | ConnectionSettings::Lnd(_)
        | ConnectionSettings::Phoenixd(_)
        | ConnectionSettings::LiquidDescriptor(_)
        | ConnectionSettings::Plugin(_)
        | ConnectionSettings::Custom(_)
        | _ => None,
    }
}

#[doc = r" Collects the sources a validated wallet or address definition watches."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects a member whose key prefix cannot be derived, or an empty or oversized set."]
pub(crate) fn watched_sources<'a>(
    members: impl IntoIterator<Item = &'a WalletMember>,
) -> Result<WatchedSources, StorageError> {
    let sources = members
        .into_iter()
        .map(|member| {
            let identity = member
                .watch_identity()
                .map_err(StorageError::invalid_because(
                    "wallet member watch identity",
                ))?;
            let kind = match identity.kind() {
                WatchKind::Chain => WatchedSourceKind::Chain,
                WatchKind::Script | _ => WatchedSourceKind::Script,
            };
            Ok(WatchedSource::new(kind, *identity.as_bytes()))
        })
        .collect::<Result<Vec<_>, StorageError>>()?;
    WatchedSources::try_new(sources)
}

#[doc = r" Rejects `settings` when another connection already watches any of `watched`."]
#[doc = r""]
#[doc = r" The storage claim remains the atomic guard; this read names the owner first."]
pub(crate) fn require_unclaimed<E>(
    read: &EngineRead<'_>,
    connection_id: ConnectionId,
    settings: &ConnectionSettings,
    watched: &WatchedSources,
) -> Result<(), E>
where
    E: From<StorageError> + From<SourceIdentityConflict>,
{
    let Some(kind) = identity_kind(settings) else {
        return Ok(());
    };
    let Some(owner) = read
        .view()
        .watched_source_owners(watched)?
        .into_iter()
        .find(|owner| *owner != connection_id)
    else {
        return Ok(());
    };
    let owner_label = read
        .connection_configuration(owner)?
        .map(|record| record.configuration.label);
    Err(SourceIdentityConflict {
        kind,
        owner,
        owner_label,
    }
    .into())
}
