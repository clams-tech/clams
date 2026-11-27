#![doc = "Builds typed settings for offline Lightning registration from a node endpoint and identity."]

use bitcoin::{Network, secp256k1::PublicKey};
use clams_engine::{LocalEngine, connections::ConnectionSetup};
use clams_storage_sqlite::api::{
    ConnectionKind,
    catalogue::{
        CoreLnConnectionConfiguration, CoreLnTransport, LndConnectionConfiguration, LndTransport,
        PhoenixdConnectionConfiguration,
    },
};

use super::{Input, Named, file};
use crate::{
    args::connection::add::lightning::{LndApi, NodeArgs},
    storage::CliResult,
};

pub(super) enum Service {
    CoreLn(Option<String>),
    Lnd(Option<LndApi>, Option<String>),
    Phoenixd(Option<u64>),
}

#[doc = "Core Lightning or LND flag settings waiting for their onchain source to be chosen."]
pub(super) struct PendingNode {
    endpoint: String,
    network: Network,
    node_id: PublicKey,
    lnd_transport: Option<LndTransport>,
    onchain_source_id: Option<String>,
}

impl PendingNode {
    #[doc = "The node's settings with `--onchain-source-id`, or the only live Bitcoin source."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects a malformed UUID, or an omitted one when no source or several sources serve Bitcoin."]
    pub(super) fn setup(self, engine: &LocalEngine) -> CliResult<ConnectionSetup> {
        let onchain_source_id = crate::connection::config_file::node_source_id(
            engine,
            self.onchain_source_id.as_deref(),
            "--onchain-source-id",
            "--onchain-source-id",
        )?;
        Ok(match self.lnd_transport {
            None => ConnectionSetup::CoreLn(CoreLnConnectionConfiguration {
                endpoint: self.endpoint,
                network: self.network,
                node_id: self.node_id,
                transport: CoreLnTransport::Rest,
                onchain_source_id,
            }),
            Some(transport) => ConnectionSetup::Lnd(LndConnectionConfiguration {
                endpoint: self.endpoint,
                network: self.network,
                node_id: self.node_id,
                transport,
                onchain_source_id,
            }),
        })
    }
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
        | ConnectionSetup::LiquidDescriptor(_)
        | ConnectionSetup::Custom(_) => return None,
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
            Service::CoreLn(_) => ConnectionKind::CoreLn,
            Service::Lnd(..) => ConnectionKind::Lnd,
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
    let (kind, lnd_transport, onchain_source_id) = match service {
        Service::CoreLn(source) => (ConnectionKind::CoreLn, None, source),
        Service::Lnd(api, source) => {
            let transport = match api.unwrap_or(LndApi::Grpc) {
                LndApi::Grpc => LndTransport::Grpc,
                LndApi::Rest => LndTransport::Rest,
            };
            (ConnectionKind::Lnd, Some(transport), source)
        }
        Service::Phoenixd(start) => {
            let setup = ConnectionSetup::Phoenixd(PhoenixdConnectionConfiguration {
                endpoint,
                network,
                node_id: bitcoin::PublicKey::new(node_id),
                history_from_millis: start.unwrap_or(0),
            });
            return Ok((setup.kind(), args.file.name, Input::Settings(setup)));
        }
    };
    let node = PendingNode {
        endpoint,
        network,
        node_id,
        lnd_transport,
        onchain_source_id,
    };
    Ok((kind, args.file.name, Input::Node(node)))
}
