#![doc = "Arguments for asserting, inspecting and deleting journal transfer correspondences."]

use clams_engine::api::TransferLinkId;
use clams_journal::decisions::{
    DEFAULT_SUGGEST_LIMIT, DEFAULT_SUGGEST_MAX_FEE_BPS, DEFAULT_SUGGEST_WINDOW_SECONDS,
    MAX_SUGGEST_FEE_BPS, MAX_SUGGEST_LIMIT, MAX_SUGGEST_WINDOW_SECONDS, MIN_SUGGEST_LIMIT,
};

use super::super::{Args, Subcommand, removal};

const SECONDS_PER_HOUR: i64 = 3_600;
const DEFAULT_WINDOW_HOURS: i64 = DEFAULT_SUGGEST_WINDOW_SECONDS.saturating_div(SECONDS_PER_HOUR);
const MAX_WINDOW_HOURS: i64 = MAX_SUGGEST_WINDOW_SECONDS.saturating_div(SECONDS_PER_HOUR);

fn parse_suggest_limit(raw: &str) -> Result<usize, String> {
    let value: usize = raw
        .parse()
        .map_err(|err| format!("invalid limit '{raw}': {err}"))?;
    if !(MIN_SUGGEST_LIMIT..=MAX_SUGGEST_LIMIT).contains(&value) {
        return Err(format!(
            "limit {value} must be between {MIN_SUGGEST_LIMIT} and {MAX_SUGGEST_LIMIT}"
        ));
    }
    Ok(value)
}

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams journals transfer suggest --json\n  clams journals transfer link --from-journal 'payment:source' --from-line principal --to-journal 'invoice:source' --to-line received --dry-run --json\n  clams journals transfer list --limit 50 --json\n  clams journals transfer delete UUID --dry-run --json\n\nRetains a user correspondence between original Counterparty or Overpayment lines with equal positive principal, the same asset and precision, a debit departure and a credit arrival. Keep fees separate. Excluding either source event or overriding either selected line's account suspends the retained link; clearing the conflict can activate it again. A source-native transfer relation cannot be replaced. Original journal IDs, posting lines and source timestamps are retained. A correspondence does not prove ownership.\n\nUses the fresh published generation offline. Link and delete support --dry-run without writing or prompting; delete asks for confirmation. Repeating the same endpoint pair retains its original identity, assertion time and revision, including while inactive. Deleting a missing ID is unchanged. Results go to stdout; errors go to stderr. Exit 0 means applied, unchanged, previewed, suggested or listed, including inactive decisions and empty lists; 1 means rejected values, unavailable/stale journals or storage failure; 2 means invalid arguments."
)]
pub(crate) struct TransferArgs {
    #[command(subcommand)]
    pub command: TransferCommand,
}

#[derive(Subcommand)]
pub(crate) enum TransferCommand {
    #[doc = "Assert a correspondence between two original principal lines."]
    Link(TransferLinkArgs),
    #[doc = "Inspect active and inactive retained correspondences, one page at a time."]
    List(TransferListArgs),
    #[doc = "Suggest candidate manual transfer pairs from unmatched counterlegs without writing."]
    Suggest(TransferSuggestArgs),
    #[doc = "Remove one retained correspondence by its stable ID."]
    Delete(TransferDeleteArgs),
}

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams journals transfer suggest\n  clams journals transfer suggest --connection Exchange --window-hours 48 --json\n  clams journals transfer suggest --asset BTC --max-fee-bps 50 --limit 20 --plain\n\nInspects unmatched non-clearing principal counterlegs in the fresh published journal generation and ranks candidate manual transfer pairs without writing. Every suggested pair passes the same eligibility rules as `clams journals transfer link`.\n\nJSON uses schema clams.journals-transfer-suggest.v1 with items, truncated, candidates_scanned, window_hours, max_fee_bps and top-level next_command (the first pair's dry-run link command, or null when none match). Results go to stdout; errors go to stderr. Exit 0 includes an empty result; 1 means rejected filters, unavailable/stale journals, missing clearing account or storage failure; 2 means invalid arguments."
)]
pub(crate) struct TransferSuggestArgs {
    #[doc = "Keep pairs where either departure or arrival belongs to this connection (label or UUID)."]
    #[arg(long, value_name = "CONNECTION")]
    pub connection: Option<String>,
    #[doc = "Keep pairs touching this asset (code or UUID), including BTC/L-BTC peg pairs."]
    #[arg(long, value_name = "ASSET")]
    pub asset: Option<String>,
    #[doc = "Inclusive lower bound on departure timestamp (RFC 3339 or YYYY-MM-DD UTC)."]
    #[arg(long, value_name = "TIMESTAMP")]
    pub from: Option<String>,
    #[doc = "Exclusive upper bound on departure timestamp (RFC 3339 or YYYY-MM-DD UTC)."]
    #[arg(long, value_name = "TIMESTAMP")]
    pub to: Option<String>,
    #[doc = "Maximum forward pairing window in hours, from 1 through 168."]
    #[arg(long, default_value_t = DEFAULT_WINDOW_HOURS, value_parser = clap::value_parser!(i64).range(1..=MAX_WINDOW_HOURS), value_name = "N")]
    pub window_hours: i64,
    #[doc = "Maximum tolerated in-transit fee in basis points, from 0 through 5000."]
    #[arg(long, default_value_t = DEFAULT_SUGGEST_MAX_FEE_BPS, value_parser = clap::value_parser!(u32).range(0..=i64::from(MAX_SUGGEST_FEE_BPS)), value_name = "N")]
    pub max_fee_bps: u32,
    #[doc = "Maximum ranked suggestions returned, from 1 through 1000."]
    #[arg(long, default_value_t = DEFAULT_SUGGEST_LIMIT, value_parser = parse_suggest_limit, value_name = "N")]
    pub limit: usize,
}

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams journals transfer list --json\n  clams journals transfer list --inactive\n  clams journals transfer list --limit 50 --cursor '<next>' --json\n\nLists retained correspondences in link-ID order with their current eligibility, including inactive ones. Pass --inactive to show only inactive links (for example after deleting a connection). JSON uses schema clams.journals-transfer-list.v1 with items and next. Pass the opaque next token to --cursor for the following page; next is null on the last page. Results go to stdout; errors go to stderr. Exit 0 includes an empty list, 1 means an invalid cursor or unavailable/stale journals, and 2 means invalid arguments."
)]
pub(crate) struct TransferListArgs {
    #[doc = "Show only inactive transfer links."]
    #[arg(long)]
    pub inactive: bool,
    #[doc = "Maximum links returned in this page, from 1 through 1000."]
    #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(u32).range(1..=1000), value_name = "N")]
    pub limit: u32,
    #[doc = "Opaque continuation token returned as next by the preceding page."]
    #[arg(long)]
    pub cursor: Option<String>,
}

#[derive(Args)]
#[command(
    after_help = "Example:\n  clams journals transfer link --from-journal JOURNAL --from-line LINE --to-journal JOURNAL --to-line LINE --dry-run --json\n\nEach endpoint uses explicit journal and line ID flags. Quote values containing spaces; colons are preserved. Select original Counterparty or Overpayment principal lines from journals get; keep fees separate.\n\n--dry-run returns status=dry_run, dry_run=true and would_change with the proposed decision, without writing. An exact repeat returns the original stored decision and its current eligibility, even when inactive. Applying a change returns applied; a repeat returns unchanged. JSON uses schema clams.journals-transfer-link.v1; its decision includes id, from, to, asserted_at, revision and eligibility. Eligibility contains active asset_id, principal, precision and clearing_account_id, or an inactive typed reason and readable message. Results go to stdout; errors go to stderr. Exit 0 means previewed, applied or unchanged; 1 means rejected values or unavailable/stale journals; 2 means invalid arguments."
)]
pub(crate) struct TransferLinkArgs {
    #[doc = "Departure journal ID from `journals list`."]
    #[arg(long, value_name = "JOURNAL")]
    pub from_journal: String,
    #[doc = "Departure debit principal line ID from `journals get`."]
    #[arg(long, value_name = "LINE")]
    pub from_line: String,
    #[doc = "Arrival journal ID from `journals list`."]
    #[arg(long, value_name = "JOURNAL")]
    pub to_journal: String,
    #[doc = "Arrival credit principal line ID from `journals get`."]
    #[arg(long, value_name = "LINE")]
    pub to_line: String,
    #[doc = "Validate and display the proposed correspondence without writing."]
    #[arg(short = 'n', long)]
    pub dry_run: bool,
}

#[derive(Args)]
#[command(
    after_help = removal::help("Examples:\n  clams journals transfer delete UUID --dry-run --json\n  clams journals transfer delete UUID --yes --json\n\nRemoves only the retained correspondence. Source journals and their timestamps remain unchanged. --dry-run returns status=dry_run, dry_run=true and would_change without writing. Applying a deletion returns applied; an absent ID returns unchanged with decision=null. JSON uses schema clams.journals-transfer-delete.v1 and retains the removed decision's id, endpoints, assertion time and revision. Its eligibility=null means eligibility was not evaluated for deletion, so missing or unusable source facts do not prevent cleanup. Results go to stdout; prompts and errors go to stderr. Exit 0 means previewed, applied or unchanged; 1 means unavailable/stale journals, declined confirmation or storage failure; 2 means invalid arguments.")
)]
pub(crate) struct TransferDeleteArgs {
    #[doc = "Stable transfer link UUID returned by link or list."]
    #[arg(value_name = "LINK_UUID")]
    pub link: TransferLinkId,
    #[command(flatten)]
    pub removal: removal::RemovalArgs,
}
