#![doc = r" Arguments of connection import, which reads an export into the connection its kind selects."]

use super::{Args, PathBuf};

const AFTER_HELP: &str = "Examples:
  clams-cli connection import --connection Gemini --input history.csv --preview
  clams-cli connection import --connection Gemini --input history.csv
  clams-cli connection import --connection River --input activity.csv
  clams-cli connection import --connection Savings --input txs.csv --mapping onchain.json --hydrate

The connection's kind selects how the file is read. A custom connection reads it with the mapping saved by connection add custom or connection configure; --preview with --mapping FILE or --template ID previews a draft mapping without saving it. A river connection reads a River Account Activity CSV, priced with the book's USD fiat asset, which connection add river registers; if that asset is not fiat at precision 2, each trade is retained for review. phoenix and phoenixd connections read the wallet's or daemon's payment-history CSV. An address, xpub, descriptor or liquid-descriptor wallet reads an onchain or liquid CSV with --mapping FILE or --template ID. A flag the kind does not use is rejected. Uses the automatically registered BTC asset. Unmatched or ambiguous rows remain review evidence; run clams-cli journals process afterwards to publish the journals.

Each import prints a receipt with source, history_coverage, archive_id, imported, revision, imported_at_millis, event_ids, review_rows and outcomes. --json prints it as JSON with schema clams.connection-import.v1 and --plain as key/value lines (event_ids.0). Repeating an imported file changes nothing and reports imported=false. Exit 0 means imported or unchanged, 1 means a rejected file, mapping, correction or book error with nothing written, and 2 means invalid arguments.";

#[derive(Args)]
#[command(
    after_help = AFTER_HELP
)]
pub(crate) struct ImportArgs {
    #[doc = r" Connection UUID or exact label. Its kind selects the import: a custom, river, phoenix or phoenixd export, or an onchain or liquid CSV into the wallet that owns the transactions."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub connection: String,
    #[doc = r" UTF-8 CSV or JSON export. Exact original bytes are retained. A mapped Lightning file replaces all mapped Lightning records on its connection, so include every record you want to keep; other statements can overlap."]
    #[arg(long)]
    pub input: PathBuf,
    #[command(flatten)]
    pub mapping: super::custom::MappingArgs,
    #[doc = "Network of a custom, phoenix or phoenixd connection's first import: bitcoin (default), testnet, testnet4, signet or regtest. Later imports use the connection's network. River is always bitcoin, and wallets use their configured network."]
    #[arg(long)]
    pub network: Option<bitcoin::Network>,
    #[doc = "Liquid genesis block hash for the first offline import into a wallet that has not synced; defaults to Liquid mainnet. Later imports use the wallet's network."]
    #[arg(long, value_name = "HASH", conflicts_with = "network")]
    pub liquid_genesis: Option<String>,
    #[doc = "custom and wallet imports: show mapped records, amounts and review reasons without importing them. Output is local and can contain wallet data."]
    #[arg(long)]
    pub preview: bool,
    #[doc = "Wallet imports: fetch missing Bitcoin or Liquid transaction details from the wallet's configured onchain source. Without it the import stays offline and rows missing those details remain in review."]
    #[arg(long, conflicts_with = "preview")]
    pub hydrate: bool,
    #[doc = r" Explicit source correction in `EVENT_ID=REVISION` form; repeat as needed."]
    #[arg(long = "correction", value_name = "EVENT_ID=REVISION")]
    pub corrections: Vec<String>,
}
