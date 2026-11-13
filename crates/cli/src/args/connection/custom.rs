#![doc = r" Arguments of the custom statement import."]

use super::{Args, PathBuf};

#[derive(Args)]
#[command(
    after_help = "Uses the automatically registered BTC asset. Supports gross BTC deposits, fee-exclusive BTC withdrawals and gross BTC/USD trades. The mapping explicitly selects columns, units, signs and timestamps. Missing fees and unmatched or ambiguous rows remain review evidence. Import retains evidence; statement replay and publication are engine-level workflows."
)]
pub(crate) struct CustomImportArgs {
    #[doc = r" Registered Custom connection UUID or case-sensitive exact label."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub connection: String,
    #[doc = r" Headered UTF-8 CSV. Exact original bytes are retained."]
    #[arg(long)]
    pub input: PathBuf,
    #[doc = r" Explicit JSON mapping file, at most 8192 bytes."]
    #[arg(long)]
    pub mapping: PathBuf,
    #[doc = r" Explicit network: bitcoin, testnet, testnet4, signet or regtest."]
    #[arg(long)]
    pub network: bitcoin::Network,
    #[doc = r" Optional USD asset UUID, denominated in dollars at precision 2."]
    #[arg(long, value_name = "UUID")]
    pub usd_asset: Option<String>,
    #[doc = r" Explicit source correction in `EVENT_ID=REVISION` form; repeat as needed."]
    #[arg(long = "correction", value_name = "EVENT_ID=REVISION")]
    pub corrections: Vec<String>,
}
