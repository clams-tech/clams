#![doc = "Endpoint identity and transport choices for direct Lightning registration."]

use super::FileArgs;
use clap::{ArgGroup, Args, ValueEnum};

#[derive(Args)]
#[command(group(ArgGroup::new("node_input").args(["endpoint", "config"])))]
pub(crate) struct NodeArgs {
    #[command(flatten)]
    pub file: FileArgs,
    #[doc = "Node identity public key from getinfo, required with --endpoint. Identifies the node whose history belongs to this connection."]
    #[arg(long, requires = "endpoint", value_name = "PUBLIC_KEY")]
    pub node_id: Option<String>,
    #[doc = "Bitcoin network for --endpoint: bitcoin (default), testnet, testnet4, signet or regtest. Match the network reported by your node."]
    #[arg(long, value_enum, requires = "endpoint", value_name = "NETWORK")]
    pub network: Option<crate::args::NetworkArg>,
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum CoreLnApi {
    #[doc = "Core Lightning's HTTPS REST service (clnrest), commonly on port 3010."]
    Rest,
    #[doc = "Core Lightning's direct Noise Commando interface (`node_id@host:port`), commonly on port 9735."]
    Commando,
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum LndApi {
    #[doc = "LND's gRPC service, commonly on port 10009."]
    Grpc,
    #[doc = "LND's HTTPS REST service, commonly on port 8080."]
    Rest,
    #[doc = "Lightning Node Connect (LNC) mailbox relay using --lnc-pairing-file."]
    Lnc,
}
