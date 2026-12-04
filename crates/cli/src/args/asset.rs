#![doc = r"Arguments of the shared asset catalogue commands."]

use super::{Args, Subcommand, ValueEnum, removal};

#[derive(Args)]
pub(crate) struct AssetArgs {
    #[command(subcommand)]
    pub command: AssetCommand,
}

#[derive(Subcommand)]
pub(crate) enum AssetCommand {
    #[doc = r" Add an asset with a generated UUID. Bitcoin and a synced Liquid network's L-BTC are registered automatically."]
    Add(AddAssetArgs),
    #[doc = r" Update supplied fields of an existing asset, selected by UUID or exact code."]
    Update(UpdateAssetArgs),
    #[doc = r" List asset definitions in canonical code order; requires an existing book."]
    List(ListAssetsArgs),
    #[doc = r" Show an asset definition selected by UUID or exact code; requires an existing book."]
    Get(GetAssetArgs),
    #[doc = r" Delete an asset definition nothing uses, selected by UUID or exact code."]
    Delete(DeleteAssetArgs),
}

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams asset add --code EUR --class fiat\n  clams asset add --code GOLD-G --label \"Gold (grams)\" --class commodity --unit gram --precision 3 --json\n\nRequires an existing book; a missing book fails with exit 1 and is not created. --label and --unit default to --code. For --class fiat, --precision defaults to 2 and --valuation defaults to native-fiat. JSON uses schema clams.asset-add.v1 with asset, root_revision and status=applied. --plain prints the asset as key/value lines. Results go to stdout; errors go to stderr. Exit 0 means added, 1 means a taken code or reference, invalid values or storage failure, and 2 means invalid arguments."
)]
pub(crate) struct AddAssetArgs {
    #[doc = r" Unique catalogue code, such as USD, ACME or GOLD-G."]
    #[arg(long)]
    pub code: String,
    #[doc = r" Human-readable asset name [default: --code]."]
    #[arg(long)]
    pub label: Option<String>,
    #[doc = r" Economic classification, independent of source references and pricing."]
    #[arg(long, value_enum)]
    pub class: AssetClassArg,
    #[doc = r" Exact quantity unit, such as share, gram, USD or sat [default: --code]."]
    #[arg(long)]
    pub unit: Option<String>,
    #[doc = r" Decimal places stored in the quantity unit, from 0 through 28 [default: 2 for --class fiat]."]
    #[arg(long)]
    pub precision: Option<u8>,
    #[doc = r" Display decimal places; defaults to precision and cannot exceed it."]
    #[arg(long)]
    pub display_precision: Option<u8>,
    #[command(flatten)]
    pub details: AssetDetailsArgs,
}

#[derive(Args)]
#[command(group(clap::ArgGroup::new("asset_edits").required(true).multiple(true).args([
    "code", "label", "class", "unit", "precision", "display_precision", "valuation",
    "issuer_code", "reference", "alias", "clear_issuer", "clear_reference", "clear_aliases"
])))]
#[command(after_help = removal::help(
    "Examples:\n  clams asset update GOLD-G --label \"Gold\" --json\n  clams asset update GOLD-G --clear-issuer --dry-run --json\n  clams asset update GOLD-G --clear-issuer --yes --json\n\nOmitted fields are retained. Supplied values overwrite stored ones without confirmation; any --clear-* flag removes data, so it is a removal. An update that repeats every stored value writes nothing and keeps the asset and root revisions. JSON uses schema clams.asset-update.v1 with asset, root_revision and status: applied for a change, unchanged for a repeat, or dry_run with dry_run=true and would_change. --plain prints the asset as key/value lines. Results go to stdout; prompts and errors go to stderr. Exit 0 means updated or previewed, 1 means an unknown asset, a taken code or reference, invalid values, declined confirmation or storage failure, and 2 means invalid arguments."
))]
pub(crate) struct UpdateAssetArgs {
    #[doc = r" Existing asset UUID or exact catalogue code."]
    #[arg(value_name = "ASSET")]
    pub asset: String,
    #[doc = r" Replacement unique catalogue code."]
    #[arg(long)]
    pub code: Option<String>,
    #[doc = r" Replacement human-readable asset name."]
    #[arg(long)]
    pub label: Option<String>,
    #[doc = r" Replacement economic classification."]
    #[arg(long, value_enum)]
    pub class: Option<AssetClassArg>,
    #[doc = r" Replacement exact quantity unit."]
    #[arg(long)]
    pub unit: Option<String>,
    #[doc = r" Replacement stored decimal places, from 0 through 28."]
    #[arg(long)]
    pub precision: Option<u8>,
    #[doc = r" Replacement display decimal places; cannot exceed precision."]
    #[arg(long)]
    pub display_precision: Option<u8>,
    #[command(flatten)]
    pub details: AssetDetailsArgs,
    #[command(flatten)]
    pub clear: ClearAssetDetailsArgs,
    #[command(flatten)]
    pub removal: removal::RemovalArgs,
}

#[derive(Args)]
#[command(
    after_help = "Example:\n  clams asset list --limit 50 --json\n\nJSON uses schema clams.asset-list.v1 with items, next and root_revision. Pass next unchanged to --cursor for the following page; next is null on the last page. --plain prints the table as tab-separated columns. Results go to stdout; errors go to stderr. Exit 0 means listed, 1 means an unavailable book, an invalid cursor or storage failure, and 2 means invalid arguments."
)]
pub(crate) struct ListAssetsArgs {
    #[doc = r" Maximum assets returned in this page (1..=1000)."]
    #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(u32).range(1..=1000), value_name = "N")]
    pub limit: u32,
    #[doc = r" JSON continuation returned by the previous page."]
    #[arg(long)]
    pub cursor: Option<String>,
}

#[derive(Args)]
#[command(
    after_help = "Example:\n  clams asset get GOLD-G --json\n\nJSON uses schema clams.asset-get.v1 with asset and root_revision. --plain prints the asset as key/value lines. Results go to stdout; errors go to stderr. Exit 0 means shown, 1 means an unknown or ambiguous asset or an unavailable book, and 2 means invalid arguments."
)]
pub(crate) struct GetAssetArgs {
    #[doc = r" Existing asset UUID or exact catalogue code."]
    #[arg(value_name = "ASSET")]
    pub asset: String,
}

#[derive(Args)]
#[command(after_help = removal::help(
    "Examples:\n  clams asset delete GOLD-G --dry-run --json\n  clams asset delete GOLD-G --yes --json\n\nRemoves the definition so asset list and get no longer show it and its code and references can be registered again. It is rejected, naming the user, while anything uses the asset: the built-in Bitcoin asset, the selected reporting currency, another asset's fixed-quote or rate-alias valuation, published journal postings (and the lots and reports built from them), or a Liquid connection whose policy asset it is, such as an automatically registered L-BTC. JSON uses schema clams.asset-delete.v1 with the deleted asset, root_revision and status=applied, or status=dry_run with dry_run=true and would_change=true. --plain prints the asset as key/value lines. Results go to stdout; prompts and errors go to stderr. Exit 0 means deleted or previewed, 1 means an unknown or used asset, declined confirmation or storage failure, and 2 means invalid arguments."
))]
pub(crate) struct DeleteAssetArgs {
    #[doc = r" Existing asset UUID or exact catalogue code."]
    #[arg(value_name = "ASSET")]
    pub asset: String,
    #[command(flatten)]
    pub removal: removal::RemovalArgs,
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum AssetClassArg {
    Bitcoin,
    Fiat,
    Stablecoin,
    Commodity,
    Equity,
    Bond,
    Other,
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum ValuationArg {
    NativeFiat,
    FixedQuote,
    RateLookup,
    RateAlias,
    Unsupported,
}

#[derive(Args)]
pub(crate) struct AssetDetailsArgs {
    #[doc = r" Pricing policy; new assets default to explicitly unsupported pricing."]
    #[arg(long, value_enum)]
    pub valuation: Option<ValuationArg>,
    #[doc = r" Quote asset UUID for fixed-quote pricing."]
    #[arg(long, requires_all = ["valuation", "quote_value"])]
    pub quote_asset: Option<String>,
    #[doc = r" Exact nonnegative quote-asset value per quantity unit."]
    #[arg(long, requires_all = ["valuation", "quote_asset"])]
    pub quote_value: Option<String>,
    #[doc = r" Base asset UUID whose pricing rate-alias uses."]
    #[arg(long, requires_all = ["valuation", "ratio"])]
    pub base_asset: Option<String>,
    #[doc = r" Exact positive base-asset quantity per quantity unit."]
    #[arg(long, requires_all = ["valuation", "base_asset"])]
    pub ratio: Option<String>,
    #[doc = r" Issuer code; provide issuer-name together with it."]
    #[arg(long, requires = "issuer_name")]
    pub issuer_code: Option<String>,
    #[doc = r" Issuer name; provide issuer-code together with it."]
    #[arg(long, requires = "issuer_code")]
    pub issuer_name: Option<String>,
    #[doc = r#" See clams config asset add for all shapes. Optional external source reference JSON, such as {"Token":{"network":"NETWORK","identity":"ID"}}. A reference is not required for stocks, bonds or physical assets."#]
    #[arg(long)]
    pub reference: Option<String>,
    #[doc = r" Alternate external source reference JSON; repeat to replace the complete alias list."]
    #[arg(long)]
    pub alias: Vec<String>,
}

#[derive(Args)]
pub(crate) struct ClearAssetDetailsArgs {
    #[doc = r" Remove issuer metadata."]
    #[arg(long, conflicts_with_all = ["issuer_code", "issuer_name"])]
    pub clear_issuer: bool,
    #[doc = r" Remove the primary external reference."]
    #[arg(long, conflicts_with = "reference")]
    pub clear_reference: bool,
    #[doc = r" Remove all alternate external references."]
    #[arg(long, conflicts_with = "alias")]
    pub clear_aliases: bool,
}
