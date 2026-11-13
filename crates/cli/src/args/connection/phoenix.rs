#![doc = r" Arguments of the Phoenix statement import."]

use super::{Args, PathBuf};

#[derive(Args)]
#[command(
    after_help = "Uses the automatically registered BTC asset. Import a local Phoenix or Phoenixd payment-history CSV; the selected subcommand must match the registered connection kind. This command does not contact a wallet or daemon. Ordinary Lightning sends and receipts are supported. Liquidity, fee-credit, mining, swap and channel activity remains review evidence. History coverage stays unknown. Import retains evidence; engine-level statement replay publishes Custom, River, Phoenix and Phoenixd activity together."
)]
pub(crate) struct PhoenixImportArgs {
    #[doc = r" Registered connection UUID or case-sensitive exact label of the selected kind."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub connection: String,
    #[doc = r" Local successful payment-history CSV. Exact original bytes are retained."]
    #[arg(long)]
    pub input: PathBuf,
    #[doc = r" Explicit network: bitcoin, testnet, testnet4, signet or regtest."]
    #[arg(long)]
    pub network: bitcoin::Network,
    #[doc = r" Explicit source correction in `EVENT_ID=REVISION` form; repeat as needed."]
    #[arg(long = "correction", value_name = "EVENT_ID=REVISION")]
    pub corrections: Vec<String>,
}
