#![doc = r" Arguments of connection import, which reads an export into the connection its kind selects."]

use super::{Args, PathBuf};
use crate::args::removal::ConfirmArgs;
use clams_engine::connections::{ClnImportDataset, LndImportDataset};
use clap::ValueEnum;

const SHORT_AFTER_HELP: &str = "Examples:
  clams connection import Gemini history.csv --dry-run
  clams connection import Gemini history.csv
  clams connection import Gemini ./exports/
  clams connection import River activity.csv
  clams connection import Savings txs.csv --mapping onchain.json --hydrate
  clams connection import MyLnd invoices.json --dataset invoices --dry-run
  clams connection import MyLnd invoices.json --dataset invoices
  clams connection import MyCln invoices.json --dataset invoices

Reads an export file (or, for custom imports, every top-level .csv file in a directory) into the connection using its stored kind (and saved mapping for custom connections). Run `clams connection import --help` for full details.";

const LONG_AFTER_HELP: &str = "Examples:
  clams connection import Gemini history.csv --dry-run
  clams connection import Gemini history.csv
  clams connection import Gemini ./exports/
  clams connection import River activity.csv
  clams connection import Savings txs.csv --mapping onchain.json --hydrate
  clams connection import MyLnd invoices.json --dataset invoices --dry-run
  clams connection import MyLnd invoices.json --dataset invoices
  clams connection import MyLnd transactions.json --dataset transactions --hydrate
  clams connection import MyCln invoices.json --dataset invoices

The connection's kind selects how the input is read. A custom connection reads it with the mapping saved by connection add custom or connection update; --dry-run with --mapping FILE or --template ID previews a draft mapping without saving it. For custom imports, PATH may be a directory: every top-level non-hidden .csv file in it is validated before anything is written, then imported in filename order (mapped Lightning files and --correction require a single file). A river connection reads a River Account Activity CSV, priced with the book's USD fiat asset, which connection add river registers; if that asset is not fiat at precision 2, each trade is retained for review. phoenix and phoenixd connections read the wallet's or daemon's payment-history CSV. An address, xpub, descriptor or liquid-descriptor wallet reads an onchain or liquid CSV with --mapping FILE or --template ID. An lnd or core-ln connection reads a raw JSON export (top-level array or native RPC response object from lncli, lightning-cli, or REST) with --dataset DATASET directly into its native archive; for lnd transactions, open-channels and closed-channels, --hydrate fetches missing raw transaction bytes and channel transactions from an onchain source (selected by --source or the connection's/book's Bitcoin source). A flag the kind does not use is rejected. Uses the automatically registered BTC asset. Replacing existing mapped Lightning records or existing node snapshot datasets (open-channels, closed-channels, wallet-outputs) asks for confirmation (use --yes in scripts or with --json). Unmatched or ambiguous rows remain review evidence; run clams journals process afterwards to publish the journals.

Each single-file statement import prints a receipt with source, history_coverage, imported, review_rows and next_command (--json schema clams.connection-import-statement.v1, preview schema clams.connection-import-statement-preview.v1, and --plain as key/value lines); single-file node and mapped Lightning imports use schema clams.connection-import-nodes.v1 and preview schema clams.connection-import-nodes-preview.v1. A directory import prints a per-file table and summary (--json schema clams.connection-import-directory.v1, preview schema clams.connection-import-directory-preview.v1). Repeating an imported file changes nothing and reports imported=false. Exit 0 means imported or unchanged, 1 means a rejected file, mapping, correction or book error with nothing written, and 2 means invalid arguments.";

#[doc = "Native node JSON dataset selected by `--dataset` on `connection import`."]
#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub(crate) enum ImportDataset {
    #[doc = "LND or Core Lightning invoices (`listinvoices`)."]
    Invoices,
    #[doc = "LND or Core Lightning outgoing payments (`listpayments` / `listsendpays`)."]
    Payments,
    #[doc = "LND or Core Lightning routing forwards (`fwdinghistory` / `listforwards`)."]
    Forwards,
    #[doc = "Core Lightning channel balance movements (`bkpr-listaccountevents` channel events)."]
    ChannelMoves,
    #[doc = "Core Lightning on-chain balance movements (`bkpr-listaccountevents` chain events)."]
    ChainMoves,
    #[doc = "LND or Core Lightning open-channel snapshot (`listchannels` / `listpeerchannels`)."]
    OpenChannels,
    #[doc = "LND or Core Lightning closed-channel snapshot (`closedchannels` / `listclosedchannels`)."]
    ClosedChannels,
    #[doc = "Core Lightning wallet outputs snapshot (`listfunds` outputs)."]
    WalletOutputs,
    #[doc = "LND or Core Lightning on-chain wallet transactions (`listchaintxns` / `listtransactions`)."]
    Transactions,
}

impl ImportDataset {
    #[doc = "Canonical CLI kebab-case name of this dataset."]
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Invoices => "invoices",
            Self::Payments => "payments",
            Self::Forwards => "forwards",
            Self::ChannelMoves => "channel-moves",
            Self::ChainMoves => "chain-moves",
            Self::OpenChannels => "open-channels",
            Self::ClosedChannels => "closed-channels",
            Self::WalletOutputs => "wallet-outputs",
            Self::Transactions => "transactions",
        }
    }

    #[doc = "Converts this dataset into an LND dataset, rejecting Core Lightning-only datasets."]
    pub(crate) const fn for_lnd(self) -> Result<LndImportDataset, &'static str> {
        match self {
            Self::Invoices => Ok(LndImportDataset::Invoices),
            Self::Payments => Ok(LndImportDataset::Payments),
            Self::Forwards => Ok(LndImportDataset::Forwards),
            Self::OpenChannels => Ok(LndImportDataset::OpenChannels),
            Self::ClosedChannels => Ok(LndImportDataset::ClosedChannels),
            Self::Transactions => Ok(LndImportDataset::Transactions),
            Self::ChannelMoves => Err(
                "--dataset channel-moves applies only to core-ln connections; LND accepts invoices, payments, forwards, open-channels, closed-channels or transactions",
            ),
            Self::ChainMoves => Err(
                "--dataset chain-moves applies only to core-ln connections; LND accepts invoices, payments, forwards, open-channels, closed-channels or transactions",
            ),
            Self::WalletOutputs => Err(
                "--dataset wallet-outputs applies only to core-ln connections; LND accepts invoices, payments, forwards, open-channels, closed-channels or transactions",
            ),
        }
    }

    #[doc = "Converts this dataset into a Core Lightning dataset."]
    pub(crate) const fn for_core_ln(self) -> ClnImportDataset {
        match self {
            Self::Invoices => ClnImportDataset::Invoices,
            Self::Payments => ClnImportDataset::Payments,
            Self::Forwards => ClnImportDataset::Forwards,
            Self::ChannelMoves => ClnImportDataset::ChannelMoves,
            Self::ChainMoves => ClnImportDataset::ChainMoves,
            Self::OpenChannels => ClnImportDataset::OpenChannels,
            Self::ClosedChannels => ClnImportDataset::ClosedChannels,
            Self::WalletOutputs => ClnImportDataset::WalletOutputs,
            Self::Transactions => ClnImportDataset::Transactions,
        }
    }
}

#[derive(Args)]
#[command(after_help = SHORT_AFTER_HELP, after_long_help = LONG_AFTER_HELP)]
pub(crate) struct ImportArgs {
    #[doc = r" Connection UUID or exact label. Its kind selects the import: a custom, river, phoenix, phoenixd, lnd or core-ln export, or an onchain or liquid CSV into the wallet that owns the transactions."]
    #[arg(value_name = "CONNECTION")]
    pub connection: String,
    #[doc = r" UTF-8 CSV or JSON export file (`-` for stdin), or for custom imports a directory whose top-level `.csv` files are imported in filename order. Exact original bytes are retained. A mapped Lightning file or node snapshot dataset replaces existing snapshot rows on its connection; other datasets can overlap."]
    #[arg(value_name = "PATH")]
    pub input: PathBuf,
    #[doc = r" Raw JSON dataset kind for lnd and core-ln imports: invoices, payments, forwards, open-channels, closed-channels, transactions (plus channel-moves, chain-moves, wallet-outputs for core-ln)."]
    #[arg(long, value_enum, value_name = "DATASET")]
    pub dataset: Option<ImportDataset>,
    #[command(flatten)]
    pub mapping: super::custom::MappingArgs,
    #[doc = "Network of a custom, phoenix, phoenixd, lnd or core-ln connection's first import: bitcoin (default), testnet, testnet4, signet or regtest. Later imports use the connection's network. River is always bitcoin, and wallets use their configured network."]
    #[arg(long, value_enum)]
    pub network: Option<crate::args::NetworkArg>,
    #[doc = "Liquid genesis block hash for the first offline import into a wallet that has not synced; defaults to Liquid mainnet. Later imports use the wallet's network."]
    #[arg(long, value_name = "HASH", conflicts_with = "network")]
    pub liquid_genesis: Option<String>,
    #[doc = "Wallet and LND chain imports: fetch missing Bitcoin or Liquid transaction details from an onchain source. Without it the import stays offline and rows missing raw bytes remain in review."]
    #[arg(long, conflicts_with = "dry_run")]
    pub hydrate: bool,
    #[doc = "Onchain source UUID or exact label used by --hydrate on an unconfigured lnd connection (defaults to the book's only Bitcoin source when omitted)."]
    #[arg(long, value_name = "SOURCE", requires = "hydrate")]
    pub source: Option<String>,
    #[doc = r" Explicit source correction in `EVENT_ID=REVISION` form; repeat as needed."]
    #[arg(long = "correction", value_name = "EVENT_ID=REVISION")]
    pub corrections: Vec<String>,
    #[command(flatten)]
    pub confirm: ConfirmArgs,
}
