#![doc = r" Arguments of the custom statement import."]

use super::{Args, PathBuf};

#[derive(Args)]
#[command(
    after_help = "Uses the automatically registered BTC asset. Supports gross BTC deposits, fee-exclusive BTC withdrawals and gross BTC/fiat trades. Declare quote_asset in the mapping for a registered fiat currency. Legacy usd and usd_cent units take --usd-asset. Use --template ID for an installed CSV template from plugin list, or --mapping FILE for a local JSON mapping. The mapping selects columns, units, signs and timestamps. Missing fees and unmatched or ambiguous rows remain review evidence. Run clams-cli journals process after import to publish the journals."
)]
pub(crate) struct CustomImportArgs {
    #[doc = r" Registered Custom connection UUID or case-sensitive exact label."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub connection: String,
    #[doc = r" Headered UTF-8 CSV. Exact original bytes are retained."]
    #[arg(long)]
    pub input: PathBuf,
    #[doc = r" JSON mapping file, at most 8192 bytes. Run clams-cli config connection import custom for the fields and a matching CSV example."]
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
    pub network: bitcoin::Network,
    #[doc = r" USD asset UUID for mappings with `usd` or `usd_cent` units. Omit for a mapping that declares `quote_asset`."]
    #[arg(long, value_name = "UUID")]
    pub usd_asset: Option<String>,
    #[doc = r" Explicit source correction in `EVENT_ID=REVISION` form; repeat as needed."]
    #[arg(long = "correction", value_name = "EVENT_ID=REVISION")]
    pub corrections: Vec<String>,
}
