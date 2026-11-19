#![doc = "Why adding or configuring a connection from settings and credentials was rejected."]

use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::StorageError;

use crate::connections::{
    AddressConnectionError, ConnectionRegistrationError, CoreLnConnectionError,
    LiquidDescriptorConnectionError, LndConnectionError, NwcConnectionError,
    PhoenixdConnectionError, WalletConnectionError, runtime_material::RuntimeMaterialError,
};

#[doc = "Why adding or configuring a connection from settings and credentials was rejected."]
#[doc = "Nothing is written when any of these is returned."]
#[derive(Debug, thiserror::Error)]
pub enum ConnectionSetupError {
    #[doc = "The registration was rejected."]
    #[error(transparent)]
    Registration(#[from] ConnectionRegistrationError),
    #[doc = "The connection to configure does not exist."]
    #[error("connection {0} does not exist")]
    MissingConnection(ConnectionId),
    #[doc = "Neither settings nor credentials were supplied."]
    #[error("nothing to configure; supply the connection's settings or credential files")]
    NothingToConfigure,
    #[doc = "Credentials were supplied for a connection that has no settings yet."]
    #[error(
        "connection {0} has no settings to check credentials against; supply its settings in the same command"
    )]
    Unconfigured(ConnectionId),
    #[doc = "The settings name another kind than the connection."]
    #[error(
        "{settings} settings cannot configure a {connection} connection; supply settings for {connection}"
    )]
    WrongKind {
        #[doc = "Kind the settings configure."]
        settings: &'static str,
        #[doc = "Kind of the connection."]
        connection: &'static str,
    },
    #[doc = "A credential file the connection's kind does not use."]
    #[error("a {credential} file does not apply to {kind} connections")]
    CredentialNotAccepted {
        #[doc = "Name of the supplied file."]
        credential: &'static str,
        #[doc = "Kind of the connection."]
        kind: &'static str,
    },
    #[doc = "The authentication credential the kind needs is neither supplied nor saved."]
    #[error(
        "a {kind} connection needs its {credential} file; a CA file alone keeps saved credentials, and this connection has none"
    )]
    CredentialRequired {
        #[doc = "Name of the missing file."]
        credential: &'static str,
        #[doc = "Kind of the connection."]
        kind: &'static str,
    },
    #[doc = "An LND credential for the other transport family."]
    #[error("an LND connection over {transport} authenticates with its {expected} file")]
    WrongLndCredential {
        #[doc = "Configured transport."]
        transport: &'static str,
        #[doc = "Name of the file that transport takes."]
        expected: &'static str,
    },
    #[doc = "A credential file does not decode."]
    #[error("the {credential} file is invalid")]
    InvalidCredential {
        #[doc = "Name of the rejected file."]
        credential: &'static str,
        #[doc = "The decoding rejection, which retains no file bytes."]
        source: RuntimeMaterialError,
    },
    #[doc = "An NWC CA was supplied without a saved pairing secret."]
    #[error("an NWC connection needs its pairing string before a CA file; supply its pairing")]
    PairingRequired,
    #[doc = "Core Lightning settings or credentials were rejected."]
    #[error(transparent)]
    CoreLn(#[from] CoreLnConnectionError),
    #[doc = "LND settings or credentials were rejected."]
    #[error(transparent)]
    Lnd(#[from] LndConnectionError),
    #[doc = "The NWC pairing or CA was rejected."]
    #[error(transparent)]
    Nwc(#[from] NwcConnectionError),
    #[doc = "Phoenixd settings or credentials were rejected."]
    #[error(transparent)]
    Phoenixd(#[from] PhoenixdConnectionError),
    #[doc = "Fixed-address settings were rejected."]
    #[error(transparent)]
    Address(#[from] AddressConnectionError),
    #[doc = "Xpub or descriptor settings were rejected."]
    #[error(transparent)]
    Wallet(#[from] WalletConnectionError),
    #[doc = "Liquid descriptor settings were rejected."]
    #[error(transparent)]
    LiquidDescriptor(#[from] LiquidDescriptorConnectionError),
    #[doc = "The write failed; nothing was stored."]
    #[error(transparent)]
    Storage(#[from] StorageError),
}
