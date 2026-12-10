#![doc = r" Exclusive claims of source identities: native Lightning nodes, NWC namespaces, watched Bitcoin sources and statement archives."]
use crate::api::catalogue::{
    ConnectionConfiguration, ConnectionSettings, LightningNodeSourceNamespace, NwcSourceNamespace,
    WatchedSource, WatchedSourceKind, WatchedSources, watches_bitcoin_scripts,
};
use crate::api::{IngestSourceScope, StorageError};
use clams_ledger::ConnectionId;
use rusqlite::{Connection, OptionalExtension as _, params};
use sha2::{Digest as _, Sha256};

use super::invalid;
use crate::codec::{connection_blob, decode_connection, hex_lower, map_sql_error};

#[derive(Clone, Copy)]
enum Kind {
    Lightning,
    Nwc,
    Chain,
    Script,
    Statement,
}

impl Kind {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Lightning => "lightning-node",
            Self::Nwc => "nwc",
            Self::Chain => "bitcoin-chain",
            Self::Script => "bitcoin-script",
            Self::Statement => "statement-archive",
        }
    }

    const fn taken(self) -> &'static str {
        match self {
            Self::Lightning => {
                "native Lightning node source namespace is reserved to another connection"
            }
            Self::Nwc => "NWC service/client source namespace is reserved to another connection",
            Self::Chain | Self::Script | Self::Statement => {
                "wallet or statement source identity is reserved to another connection"
            }
        }
    }
}

fn owner(
    db: &Connection,
    kind: Kind,
    identity: &str,
) -> Result<Option<ConnectionId>, StorageError> {
    let owner: Option<Vec<u8>> = db
        .query_row(
            "SELECT owner_connection_id FROM source_identity_reservations WHERE kind=?1 AND identity=?2",
            params![kind.as_str(), identity],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| map_sql_error("reading source reservation", error))?;
    owner.as_deref().map(decode_connection).transpose()
}

fn claim(
    db: &Connection,
    kind: Kind,
    identity: &str,
    claimant: ConnectionId,
) -> Result<(), StorageError> {
    match owner(db, kind, identity)? {
        Some(existing) if existing == claimant => Ok(()),
        Some(_) => Err(invalid(kind.taken())),
        None => db
            .execute(
                "INSERT INTO source_identity_reservations(kind,identity,owner_connection_id) VALUES(?1,?2,?3)",
                params![kind.as_str(), identity, connection_blob(claimant).as_slice()],
            )
            .map(|_| ())
            .map_err(|error| map_sql_error("claiming source reservation", error)),
    }
}

#[doc = r" Reservation key of a native node namespace: protocol, network, then the participant."]
#[doc = r""]
#[doc = r" Protocol and network labels never contain `:` and the participant comes last, so"]
#[doc = r" equal namespaces share a key and different namespaces never do."]
fn lightning_identity(namespace: &LightningNodeSourceNamespace) -> String {
    format!(
        "{}:{}:{}",
        namespace.protocol().as_str(),
        namespace.network().label(),
        namespace.participant()
    )
}

#[doc = r" Reservation key of an NWC namespace: the service and client x-only keys in hex."]
fn nwc_identity(namespace: &NwcSourceNamespace) -> String {
    format!(
        "{}:{}",
        hex_lower(namespace.service_pubkey()),
        hex_lower(namespace.client_pubkey())
    )
}

fn lightning_scope(
    configuration: &ConnectionConfiguration,
) -> Result<Option<IngestSourceScope>, StorageError> {
    Ok(match &configuration.settings {
        Some(ConnectionSettings::CoreLn(settings)) => Some(settings.source_scope()?),
        Some(ConnectionSettings::Lnd(settings)) => Some(settings.source_scope()?),
        Some(ConnectionSettings::Phoenixd(settings)) => Some(settings.source_scope()?),
        _ => None,
    })
}

#[doc = r" Claims the native node or NWC namespace a configuration names, for its connection."]
#[doc = r" The claim outlives detaching and reconfiguring a live connection; deleting the connection releases it."]
pub(crate) fn claim_node_sources(
    db: &Connection,
    configuration: &ConnectionConfiguration,
) -> Result<(), StorageError> {
    if let Some(scope) = lightning_scope(configuration)? {
        let namespace = LightningNodeSourceNamespace::try_from_scope(&scope)?;
        claim(
            db,
            Kind::Lightning,
            &lightning_identity(&namespace),
            configuration.connection_id,
        )?;
    }
    if let Some(ConnectionSettings::Nwc(settings)) = &configuration.settings {
        claim(
            db,
            Kind::Nwc,
            &nwc_identity(settings.source_namespace()),
            configuration.connection_id,
        )?;
    }
    Ok(())
}

pub(crate) fn lightning_owner(
    db: &Connection,
    namespace: &LightningNodeSourceNamespace,
) -> Result<Option<ConnectionId>, StorageError> {
    owner(db, Kind::Lightning, &lightning_identity(namespace))
}

pub(crate) fn nwc_owner(
    db: &Connection,
    namespace: &NwcSourceNamespace,
) -> Result<Option<ConnectionId>, StorageError> {
    owner(db, Kind::Nwc, &nwc_identity(namespace))
}

fn statement_archive_identity(source: &str, original: &[u8]) -> String {
    let mut digest = Sha256::new();
    digest.update(source.as_bytes());
    digest.update(original);
    hex_lower(digest.finalize())
}

pub(crate) fn claim_statement_archive(
    db: &Connection,
    claimant: ConnectionId,
    source: &str,
    original: &[u8],
) -> Result<(), StorageError> {
    claim(
        db,
        Kind::Statement,
        &statement_archive_identity(source, original),
        claimant,
    )
}

#[doc = r" Releases one statement-archive identity reservation owned by `claimant`."]
pub(crate) fn release_statement_archive(
    db: &Connection,
    claimant: ConnectionId,
    source: &str,
    original: &[u8],
) -> Result<(), StorageError> {
    db.execute(
        "DELETE FROM source_identity_reservations WHERE kind=?1 AND identity=?2 AND owner_connection_id=?3",
        params![
            Kind::Statement.as_str(),
            statement_archive_identity(source, original),
            connection_blob(claimant).as_slice()
        ],
    )
    .map(|_| ())
    .map_err(|error| map_sql_error("releasing statement archive reservation", error))
}

const fn watched_kind(source: &WatchedSource) -> Kind {
    match source.kind() {
        WatchedSourceKind::Chain => Kind::Chain,
        WatchedSourceKind::Script => Kind::Script,
    }
}

#[doc = r" Releases every source identity `claimant` holds, so the same node, wallet or archive can be"]
#[doc = r" added again as a new connection."]
pub(crate) fn release_all(db: &Connection, claimant: ConnectionId) -> Result<(), StorageError> {
    db.execute(
        "DELETE FROM source_identity_reservations WHERE owner_connection_id=?1",
        params![connection_blob(claimant).as_slice()],
    )
    .map(|_| ())
    .map_err(|error| map_sql_error("releasing source reservations", error))
}

#[doc = r" Replaces every source `claimant` watches with `watched`, or releases them for `None`."]
#[doc = r""]
#[doc = r" Callers run it inside the configuration write, so a rejected claim also restores"]
#[doc = r" the released sources."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects a source another connection already watches."]
pub(crate) fn replace_watched(
    db: &Connection,
    claimant: ConnectionId,
    watched: Option<&WatchedSources>,
) -> Result<(), StorageError> {
    db.execute(
        "DELETE FROM source_identity_reservations WHERE owner_connection_id=?1 AND kind IN (?2,?3)",
        params![
            connection_blob(claimant).as_slice(),
            Kind::Chain.as_str(),
            Kind::Script.as_str()
        ],
    )
    .map_err(|error| map_sql_error("releasing watched source reservations", error))?;
    for source in watched.into_iter().flat_map(WatchedSources::iter) {
        claim(
            db,
            watched_kind(source),
            &hex_lower(source.digest()),
            claimant,
        )?;
    }
    Ok(())
}

#[doc = r" Returns the owners of the claims on any of `watched`, in the set's canonical order."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects a malformed set."]
pub(crate) fn watched_owners(
    db: &Connection,
    watched: &WatchedSources,
) -> Result<Vec<ConnectionId>, StorageError> {
    watched.validate()?;
    let mut owners = Vec::new();
    for source in watched.iter() {
        if let Some(found) = owner(db, watched_kind(source), &hex_lower(source.digest()))? {
            owners.push(found);
        }
    }
    Ok(owners)
}

#[doc = r" Whether a live configuration holds the claims its settings call for."]
pub(crate) fn configuration_matches(
    db: &Connection,
    configuration: &ConnectionConfiguration,
) -> Result<bool, StorageError> {
    let connection = configuration.connection_id;
    if let Some(scope) = lightning_scope(configuration)? {
        let Some(namespace) =
            StorageError::accepted(LightningNodeSourceNamespace::try_from_scope(&scope))?
        else {
            return Ok(false);
        };
        return Ok(lightning_owner(db, &namespace)? == Some(connection));
    }
    if let Some(ConnectionSettings::Nwc(settings)) = &configuration.settings {
        return Ok(nwc_owner(db, settings.source_namespace())? == Some(connection));
    }
    Ok(true)
}

#[doc = r" Whether a live configuration watches sources exactly when its settings watch scripts."]
pub(crate) fn watched_matches(
    db: &Connection,
    configuration: &ConnectionConfiguration,
) -> Result<bool, StorageError> {
    let owned: u64 = db
        .query_row(
            "SELECT count(*) FROM source_identity_reservations WHERE owner_connection_id=?1 AND kind IN (?2,?3)",
            params![
                connection_blob(configuration.connection_id).as_slice(),
                Kind::Chain.as_str(),
                Kind::Script.as_str()
            ],
            |row| row.get(0),
        )
        .map_err(|error| map_sql_error("counting watched source reservations", error))?;
    let watches = configuration
        .settings
        .as_ref()
        .is_some_and(watches_bitcoin_scripts);
    Ok(watches == (owned != 0))
}

#[doc = r" Reports watched-source claims whose owner has no live configuration."]
pub(crate) fn integrity_issues(db: &Connection) -> Result<Vec<String>, StorageError> {
    let orphaned: u64 = db
        .query_row(
            "SELECT count(*) FROM source_identity_reservations r WHERE kind IN (?1,?2) AND NOT EXISTS(SELECT 1 FROM catalogue_connection_configurations c WHERE c.id=r.owner_connection_id AND c.deleted_revision IS NULL)",
            params![Kind::Chain.as_str(), Kind::Script.as_str()],
            |row| row.get(0),
        )
        .map_err(|error| map_sql_error("checking watched source owners", error))?;
    if orphaned == 0 {
        return Ok(Vec::new());
    }
    Ok(vec![format!(
        "watched source reservations: {orphaned} without a configured owner"
    )])
}
