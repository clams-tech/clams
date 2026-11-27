#![doc = r" Arguments of connection import, which reads an export into the connection its kind selects."]

use super::{Args, PathBuf};
use crate::args::removal::ConfirmArgs;

const SHORT_AFTER_HELP: &str = "Examples:
  clams connection import Gemini history.csv --dry-run
  clams connection import Gemini history.csv
  clams connection import Gemini ./exports/
  clams connection import River activity.csv
  clams connection import Savings txs.csv --mapping onchain.json --hydrate

Reads an export file (or, for custom imports, every top-level .csv file in a directory) into the connection using its stored kind (and saved mapping for custom connections). Run `clams connection import --help` for full details.";

const LONG_AFTER_HELP: &str = "Examples:
  clams connection import Gemini history.csv --dry-run
  clams connection import Gemini history.csv
  clams connection import Gemini ./exports/
  clams connection import River activity.csv
  clams connection import Savings txs.csv --mapping onchain.json --hydrate

The connection's kind selects how the input is read. A custom connection reads it with the mapping saved by connection add custom or connection update; --dry-run with --mapping FILE or --template ID previews a draft mapping without saving it. For custom imports, PATH may be a directory: every top-level non-hidden .csv file in it is validated before anything is written, then imported in filename order (mapped Lightning files and --correction require a single file). A river connection reads a River Account Activity CSV, priced with the book's USD fiat asset, which connection add river registers; if that asset is not fiat at precision 2, each trade is retained for review. phoenix and phoenixd connections read the wallet's or daemon's payment-history CSV. An address, xpub, descriptor or liquid-descriptor wallet reads an onchain or liquid CSV with --mapping FILE or --template ID. A flag the kind does not use is rejected. Uses the automatically registered BTC asset. Replacing existing mapped Lightning records asks for confirmation (use --yes in scripts or with --json). Unmatched or ambiguous rows remain review evidence; run clams journals process afterwards to publish the journals.

Each single-file import prints a receipt with source, history_coverage, archive_id, imported, revision, imported_at_millis, event_ids, review_rows, outcomes and next_command (--json schema clams.connection-import.v1, preview schema clams.connection-import-preview.v1, and --plain as key/value lines such as event_ids.0). A directory import prints a per-file table and summary (--json schema clams.connection-import-directory.v1, preview schema clams.connection-import-directory-preview.v1). Repeating an imported file changes nothing and reports imported=false. Exit 0 means imported or unchanged, 1 means a rejected file, mapping, correction or book error with nothing written, and 2 means invalid arguments.";

#[derive(Args)]
#[command(after_help = SHORT_AFTER_HELP, after_long_help = LONG_AFTER_HELP)]
pub(crate) struct ImportArgs {
    #[doc = r" Connection UUID or exact label. Its kind selects the import: a custom, river, phoenix or phoenixd export, or an onchain or liquid CSV into the wallet that owns the transactions."]
    #[arg(value_name = "CONNECTION")]
    pub connection: String,
    #[doc = r" UTF-8 CSV or JSON export file (`-` for stdin), or for custom imports a directory whose top-level `.csv` files are imported in filename order. Exact original bytes are retained. A mapped Lightning file replaces all mapped Lightning records on its connection, so include every record you want to keep; other statements can overlap."]
    #[arg(value_name = "PATH")]
    pub input: PathBuf,
    #[command(flatten)]
    pub mapping: super::custom::MappingArgs,
    #[doc = "Network of a custom, phoenix or phoenixd connection's first import: bitcoin (default), testnet, testnet4, signet or regtest. Later imports use the connection's network. River is always bitcoin, and wallets use their configured network."]
    #[arg(long)]
    pub network: Option<bitcoin::Network>,
    #[doc = "Liquid genesis block hash for the first offline import into a wallet that has not synced; defaults to Liquid mainnet. Later imports use the wallet's network."]
    #[arg(long, value_name = "HASH", conflicts_with = "network")]
    pub liquid_genesis: Option<String>,
    #[doc = "Wallet imports: fetch missing Bitcoin or Liquid transaction details from the wallet's configured onchain source. Without it the import stays offline and rows missing those details remain in review."]
    #[arg(long, conflicts_with = "dry_run")]
    pub hydrate: bool,
    #[doc = r" Explicit source correction in `EVENT_ID=REVISION` form; repeat as needed."]
    #[arg(long = "correction", value_name = "EVENT_ID=REVISION")]
    pub corrections: Vec<String>,
    #[command(flatten)]
    pub confirm: ConfirmArgs,
}
