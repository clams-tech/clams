#![doc = "Endpoint identity and transport choices for direct Lightning registration."]

use super::FileArgs;
use clap::{ArgGroup, Args, ValueEnum};

#[derive(Args)]
#[command(group(ArgGroup::new("node_input").required(true).args(["endpoint", "config"])))]
pub(crate) struct NodeArgs {
    #[command(flatten)]
    pub file: FileArgs,
    #[doc = "Node identity public key from getinfo, required with --endpoint. Identifies the node whose history belongs to this connection."]
    #[arg(long, requires = "endpoint", value_name = "PUBLIC_KEY")]
    pub node_id: Option<String>,
    #[doc = "Bitcoin network for --endpoint: bitcoin (default), testnet, testnet4, signet or regtest. Match the network reported by your node."]
    #[arg(long, requires = "endpoint", value_name = "NETWORK")]
    pub network: Option<bitcoin::Network>,
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum LndApi {
    #[doc = "LND's gRPC service, commonly on port 10009."]
    Grpc,
    #[doc = "LND's HTTPS REST service, commonly on port 8080."]
    Rest,
}
