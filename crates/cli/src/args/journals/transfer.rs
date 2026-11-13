#![doc = "Arguments for asserting, inspecting and deleting journal transfer correspondences."]

use clams_ledger::Uuid;

use super::super::{Args, Subcommand, removal};

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams-cli journals transfer link --from 'payment:source' principal --to 'invoice:source' received --dry-run --json\n  clams-cli journals transfer list --limit 50 --json\n  clams-cli journals transfer delete --link UUID --dry-run --json\n\nRetains a user correspondence between original Counterparty or Overpayment lines with equal positive principal, the same asset and precision, a debit departure and a credit arrival. Keep fees separate. Excluding either source event or overriding either selected line's account suspends the retained link; clearing the conflict can activate it again. A source-native transfer relation cannot be replaced. Original journal IDs, posting lines and source timestamps are retained. A correspondence does not prove ownership.\n\nUses the fresh published generation offline. Link and delete support --dry-run without writing or prompting; delete asks for confirmation. Repeating the same endpoint pair retains its original identity, assertion time and revision, including while inactive. Deleting a missing ID is unchanged. Results go to stdout; errors go to stderr. Exit 0 means applied, unchanged, previewed or listed, including inactive decisions and empty lists; 1 means rejected values, unavailable/stale journals or storage failure; 2 means invalid arguments."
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
    #[doc = "Remove one retained correspondence by its stable ID."]
    Delete(TransferDeleteArgs),
}

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams-cli journals transfer list --json\n  clams-cli journals transfer list --limit 50 --cursor '<next>' --json\n\nLists retained correspondences in link-ID order with their current eligibility, including inactive ones. JSON uses schema clams.journals-transfer-list.v1 with items and next. Pass the compact JSON next object to --cursor for the following page; next is null on the last page. Results go to stdout; errors go to stderr. Exit 0 includes an empty list, 1 means an invalid cursor or unavailable/stale journals, and 2 means invalid arguments."
)]
pub(crate) struct TransferListArgs {
    #[doc = "Maximum links returned in this page, from 1 through 1000."]
    #[arg(long, default_value_t = 100)]
    pub limit: u32,
    #[doc = "JSON next object from the preceding page."]
    #[arg(long)]
    pub cursor: Option<String>,
}

#[derive(Args)]
#[command(
    after_help = "Example:\n  clams-cli journals transfer link --from JOURNAL LINE --to JOURNAL LINE --dry-run --json\n\nEach endpoint flag takes exactly two separate values: an opaque journal ID and an opaque line ID. Quote values containing spaces; colons and leading dashes are preserved. There is no compact endpoint syntax. Select original Counterparty or Overpayment principal lines from journals get; keep fees separate.\n\n--dry-run returns status=dry_run, dry_run=true and would_change with the proposed decision, without writing. An exact repeat returns the original stored decision and its current eligibility, even when inactive. Applying a change returns applied; a repeat returns unchanged. JSON uses schema clams.journals-transfer-link.v1; its decision includes id, from, to, asserted_at, revision and eligibility. Eligibility contains active asset_id, principal, precision and clearing_account_id, or an inactive typed reason and readable message. Results go to stdout; errors go to stderr. Exit 0 means previewed, applied or unchanged; 1 means rejected values or unavailable/stale journals; 2 means invalid arguments."
)]
pub(crate) struct TransferLinkArgs {
    #[doc = "Departure journal ID and debit principal line ID, as two separate values."]
    #[arg(long, num_args = 2, value_names = ["JOURNAL", "LINE"], required = true, allow_hyphen_values = true, action = clap::ArgAction::Set)]
    pub from: Vec<String>,
    #[doc = "Arrival journal ID and credit principal line ID, as two separate values."]
    #[arg(long, num_args = 2, value_names = ["JOURNAL", "LINE"], required = true, allow_hyphen_values = true, action = clap::ArgAction::Set)]
    pub to: Vec<String>,
    #[doc = "Validate and display the proposed correspondence without writing."]
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Args)]
#[command(
    after_help = removal::help("Examples:\n  clams-cli journals transfer delete --link UUID --dry-run --json\n  clams-cli journals transfer delete --link UUID --yes --json\n\nRemoves only the retained correspondence. Source journals and their timestamps remain unchanged. --dry-run returns status=dry_run, dry_run=true and would_change without writing. Applying a deletion returns applied; an absent ID returns unchanged with decision=null. JSON uses schema clams.journals-transfer-delete.v1 and retains the removed decision's id, endpoints, assertion time and revision. Its eligibility=null means eligibility was not evaluated for deletion, so missing or unusable source facts do not prevent cleanup. Results go to stdout; prompts and errors go to stderr. Exit 0 means previewed, applied or unchanged; 1 means unavailable/stale journals, declined confirmation or storage failure; 2 means invalid arguments.")
)]
pub(crate) struct TransferDeleteArgs {
    #[doc = "Stable transfer link UUID returned by link or list."]
    #[arg(long, value_name = "UUID")]
    pub link: Uuid,
    #[command(flatten)]
    pub removal: removal::RemovalArgs,
}
