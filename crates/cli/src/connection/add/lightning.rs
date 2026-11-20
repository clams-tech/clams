#![doc = "Builds typed settings for offline Lightning registration from a node endpoint and identity."]

use bitcoin::{Network, secp256k1::PublicKey};
use clams_engine::connections::ConnectionSetup;
use clams_storage_sqlite::api::{
    ConnectionKind,
    catalogue::{
        CoreLnConnectionConfiguration, CoreLnSyncProfile, CoreLnTransport,
        LndConnectionConfiguration, LndSyncProfile, LndTransport, PhoenixdConnectionConfiguration,
    },
};

use super::{Input, Named, file};
use crate::{
    args::connection::add::lightning::{LndApi, NodeArgs},
    storage::CliResult,
};

#[derive(Clone, Copy)]
pub(super) enum Service {
    CoreLn,
    Lnd(Option<LndApi>),
    Phoenixd(Option<u64>),
}

pub(super) fn missing_auth(
    setup: &ConnectionSetup,
    files: &crate::args::connection::credentials::CredentialArgs,
) -> Option<&'static str> {
    use crate::connection::credential_files::{flag_name, lnd_auth, supplied};
    use clams_engine::connections::CredentialFile;
    let auth = match setup {
        ConnectionSetup::CoreLn(_) => CredentialFile::Rune,
        ConnectionSetup::Lnd(settings) => lnd_auth(settings.transport),
        ConnectionSetup::Phoenixd(_) => CredentialFile::Password,
        ConnectionSetup::Nwc(_)
        | ConnectionSetup::Address(_)
        | ConnectionSetup::XPub(_)
        | ConnectionSetup::Descriptor(_)
        | ConnectionSetup::LiquidDescriptor(_) => return None,
    };
    supplied(files, auth).is_none().then_some(flag_name(auth))
}

pub(super) fn registration(
    args: NodeArgs,
    endpoint: Option<String>,
    service: Service,
) -> CliResult<(ConnectionKind, Named, Input)> {
    let Some(endpoint) = endpoint else {
        let kind = match service {
            Service::CoreLn => ConnectionKind::CoreLn,
            Service::Lnd(_) => ConnectionKind::Lnd,
            Service::Phoenixd(_) => ConnectionKind::Phoenixd,
        };
        return Ok(file(kind, args.file));
    };
    let node_id: PublicKey = args
        .node_id
        .as_deref()
        .ok_or("supply --node-id with --endpoint")?
        .parse()
        .map_err(crate::failure::context(
            "invalid --node-id; copy the node identity public key from getinfo",
        ))?;
    let network = args.network.unwrap_or(Network::Bitcoin);
    let setup = match service {
        Service::CoreLn => ConnectionSetup::CoreLn(CoreLnConnectionConfiguration {
            endpoint,
            network,
            node_id,
            transport: CoreLnTransport::Rest,
            sync_profile: CoreLnSyncProfile::SettlementHistory,
            onchain_source_id: None,
        }),
        Service::Lnd(api) => ConnectionSetup::Lnd(LndConnectionConfiguration {
            endpoint,
            network,
            node_id,
            transport: match api.unwrap_or(LndApi::Grpc) {
                LndApi::Grpc => LndTransport::Grpc,
                LndApi::Rest => LndTransport::Rest,
            },
            profile: LndSyncProfile::SettlementHistory,
            onchain_source_id: None,
        }),
        Service::Phoenixd(start) => ConnectionSetup::Phoenixd(PhoenixdConnectionConfiguration {
            endpoint,
            network,
            node_id: bitcoin::PublicKey::new(node_id),
            history_from_millis: start.unwrap_or(0),
        }),
    };
    Ok((setup.kind(), args.file.name, Input::Settings(setup)))
}
