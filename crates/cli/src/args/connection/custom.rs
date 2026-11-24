#![doc = r" Arguments of the custom statement import."]

use super::{Args, PathBuf};

#[derive(Args)]
#[command(
    after_help = "Uses the automatically registered BTC asset. Select exchange, wallet, node or on-chain field semantics with the mapping. Use --preview --json to inspect the interpreted rows before import. Declare quote_asset or quote_assets in the mapping for registered fiat or stablecoin currencies. Legacy usd and usd_cent units take --usd-asset. Use --template ID for an installed CSV template from plugin list, or --mapping FILE for a local JSON mapping. The mapping selects columns, units, signs and timestamps. Unmatched or ambiguous rows remain review evidence. Run clams-cli journals process after import to publish the journals."
)]
pub(crate) struct CustomImportArgs {
    #[doc = r" Target connection UUID or exact label. On-chain imports use the wallet whose scripts establish ownership."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub connection: String,
    #[doc = r" UTF-8 CSV or JSON export selected by the mapping. A Lightning file replaces all mapped Lightning records on this connection. Include every record you want to keep. Exchange statements can overlap."]
    #[arg(long)]
    pub input: PathBuf,
    #[doc = r" JSON mapping file, at most 32768 bytes. Run clams-cli config connection import custom for the fields and a matching CSV example."]
    #[arg(
        long,
        required_unless_present = "template",
        conflicts_with = "template"
    )]
    pub mapping: Option<PathBuf>,
    #[doc = "Installed CSV template plugin ID from plugin list."]
    #[arg(long, value_name = "ID")]
    pub template: Option<clams_journal::plugin::PluginId>,
    #[doc = r" Explicit network: bitcoin, testnet, testnet4, signet or regtest."]
    #[arg(long)]
    pub network: Option<bitcoin::Network>,
    #[doc = "Liquid network genesis block hash. Required for the first offline import if the wallet has no retained network."]
    #[arg(long, value_name = "HASH", conflicts_with = "network")]
    pub liquid_genesis: Option<String>,
    #[doc = "Show mapped records, amounts and review reasons without importing them. Output is local and can contain wallet data."]
    #[arg(long)]
    pub preview: bool,
    #[doc = "Fetch missing Bitcoin or Liquid transaction details from this saved source UUID or exact label."]
    #[arg(long, value_name = "SOURCE", conflicts_with = "preview")]
    pub hydrate: Option<String>,
    #[doc = r" USD asset UUID for mappings with `usd` or `usd_cent` units. Omit for a mapping that declares `quote_asset`."]
    #[arg(long, value_name = "UUID")]
    pub usd_asset: Option<String>,
    #[doc = r" Explicit source correction in `EVENT_ID=REVISION` form; repeat as needed."]
    #[arg(long = "correction", value_name = "EVENT_ID=REVISION")]
    pub corrections: Vec<String>,
}
