#![doc = "Arguments for chart account reads and edits."]

use clams_engine::api::catalogue::NormalBalance;

use super::{Args, Subcommand, ValueEnum, removal};

#[derive(Args)]
pub(crate) struct ChartArgs {
    #[command(subcommand)]
    pub command: ChartCommand,
}

#[derive(Subcommand)]
pub(crate) enum ChartCommand {
    #[doc = "List account keys, hierarchy-indented labels, kinds, parents and UUIDs in display order, using an opaque continuation cursor."]
    List(ListAccountsArgs),
    #[doc = "Get an account by UUID or case-sensitive exact label. Ambiguous labels are rejected."]
    Get(GetAccountArgs),
    #[doc = "Add a custom account beneath a required parent."]
    Add(AddAccountArgs),
    #[doc = "Update an account's label or description without reprocessing journals. Its parent cannot change."]
    Update(UpdateAccountArgs),
    #[doc = "Retire a custom subaccount, keeping its identity and postings; journals then need reprocessing."]
    Retire(RetireAccountArgs),
    #[doc = "Unretire a retired custom subaccount under its live parent; journals then need reprocessing."]
    Unretire(UnretireAccountArgs),
}

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams chart list\n  clams chart list --limit 200 --json\n\nJSON uses schema clams.chart-list.v1 with items and next; pass next unchanged to --cursor for another page."
)]
pub(crate) struct ListAccountsArgs {
    #[doc = "Maximum accounts returned in this page (1..=1000)."]
    #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(u32).range(1..=1000), value_name = "N")]
    pub limit: u32,
    #[doc = "Opaque continuation token returned as next by the previous list invocation."]
    #[arg(long)]
    pub cursor: Option<String>,
}

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams chart get \"Assets\"\n  clams chart get 00000000-0000-4000-8000-000000000001 --json\n\nJSON uses schema clams.chart-get.v1 with the account's id, key, label, description, kind, normal_balance, parent, order and revision."
)]
pub(crate) struct GetAccountArgs {
    #[doc = "Account UUID or case-sensitive exact label, such as \"Assets\"."]
    #[arg(value_name = "ACCOUNT")]
    pub account: String,
}

#[doc = "Normal balance side chosen on the command line."]
#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum BalanceArg {
    Debit,
    Credit,
}

impl From<BalanceArg> for NormalBalance {
    fn from(value: BalanceArg) -> Self {
        match value {
            BalanceArg::Debit => Self::Debit,
            BalanceArg::Credit => Self::Credit,
        }
    }
}

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams chart add --label \"Travel\" --parent \"Expenses\"\n  clams chart add --key expenses.travel --label \"Travel\" --parent \"Expenses\"\n  clams chart add --key income.consulting --label \"Consulting\" --parent \"Income\" --dry-run --json\n\nWhen --key is omitted, Clams derives `<parent.key>.<slug(label)>`. Explicit keys must start with a lowercase ASCII letter and contain lowercase alphanumeric segments separated by single '.', '-' or '_' characters. Adding a new account does not require reprocessing journals. JSON uses schema clams.chart-add.v1 with account_id, key, label, description, revision, journals_need_reprocessing, root_revision, next_command and status (applied or dry_run)."
)]
pub(crate) struct AddAccountArgs {
    #[doc = "Unique machine-readable key (optional; defaults to `<parent.key>.<slug(label)>`); cannot be edited later."]
    #[arg(long)]
    pub key: Option<String>,
    #[doc = "Display label, unique among siblings."]
    #[arg(long)]
    pub label: String,
    #[doc = "Optional description of the account's purpose."]
    #[arg(long)]
    pub description: Option<String>,
    #[doc = "Parent UUID or case-sensitive exact label. The child inherits its classification and cannot move later."]
    #[arg(long, value_name = "ACCOUNT")]
    pub parent: String,
    #[doc = "Contra side; omitted means the conventional side for the parent's classification."]
    #[arg(long, value_enum)]
    pub normal_balance: Option<BalanceArg>,
    #[doc = "Sibling display order."]
    #[arg(long, default_value_t = 0)]
    pub order: i64,
    #[doc = "Validate the edit and write nothing."]
    #[arg(short = 'n', long)]
    pub dry_run: bool,
}

#[derive(Args)]
#[command(group(clap::ArgGroup::new("account_edits").required(true).multiple(true).args([
    "label", "description", "clear_description"
])))]
#[command(after_help = removal::help(
    "Examples:\n  clams chart update \"Assets\" --label \"Holdings\"\n  clams chart update \"Assets\" --clear-description --yes --json\n\nOmitted fields retain their values. Setting a label or description overwrites it without confirmation; --clear-description removes the description, so it is a removal. JSON uses schema clams.chart-update.v1 with account_id, key, label, description, revision, journals_need_reprocessing, root_revision and status (applied or dry_run)."
))]
pub(crate) struct UpdateAccountArgs {
    #[doc = "Account UUID or case-sensitive exact label."]
    #[arg(value_name = "ACCOUNT")]
    pub account: String,
    #[doc = "New display label, unique among siblings."]
    #[arg(long)]
    pub label: Option<String>,
    #[doc = "Replace the description. Omitted fields retain their values."]
    #[arg(long, conflicts_with = "clear_description")]
    pub description: Option<String>,
    #[doc = "Remove the description."]
    #[arg(long)]
    pub clear_description: bool,
    #[command(flatten)]
    pub removal: removal::RemovalArgs,
}

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams chart retire \"Travel\" --dry-run --json\n  clams chart retire \"Travel\" --reparent-children --json\n\nKeeps the account identity and existing postings while removing it from the live chart; journals then need reprocessing. JSON uses schema clams.chart-retire.v1 with account_id, key, label, description, revision, journals_need_reprocessing, root_revision, next_command and status (applied or dry_run)."
)]
pub(crate) struct RetireAccountArgs {
    #[doc = "Custom subaccount UUID or case-sensitive exact label. Root and system accounts cannot retire."]
    #[arg(value_name = "ACCOUNT")]
    pub account: String,
    #[doc = "Move child accounts to the retired account's parent instead of refusing."]
    #[arg(long)]
    pub reparent_children: bool,
    #[doc = "Validate the edit and write nothing."]
    #[arg(short = 'n', long)]
    pub dry_run: bool,
}

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams chart unretire UUID --dry-run --json\n  clams chart unretire \"Trips\" --json\n\nReverses chart retire: the account returns to the live chart with its identity, key, label, description, kind and parent; journals then need reprocessing. It is rejected if the account is not retired, is not a custom subaccount, or its parent is retired (unretire the parent first). Children that retire --reparent-children moved to the parent stay there; unretire does not move them back.\n\nJSON uses schema clams.chart-unretire.v1 with account_id, key, label, description, revision, journals_need_reprocessing, root_revision and status=applied; --dry-run validates the edit, writes nothing and returns status=dry_run, dry_run=true and would_change=true. Results go to stdout; errors go to stderr. Exit 0 means unretired or previewed, 1 means a rejected or unknown account or storage failure, and 2 means invalid arguments."
)]
pub(crate) struct UnretireAccountArgs {
    #[doc = "Retired custom subaccount UUID, which retire prints, or its case-sensitive exact label."]
    #[arg(value_name = "ACCOUNT")]
    pub account: String,
    #[doc = "Validate the edit and write nothing."]
    #[arg(short = 'n', long)]
    pub dry_run: bool,
}
