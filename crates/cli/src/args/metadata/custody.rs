#![doc = "Arguments for classifying source events as third-party custody under `clams metadata custody`."]

use clams_storage_sqlite::api::event_metadata::CustodialFeePayer;
use clap::ValueEnum;

use super::super::{Args, Subcommand, removal};

#[doc = "Who bears transaction fees on an event classified as third-party custody."]
#[derive(Clone, Copy, Default, ValueEnum)]
pub(crate) enum FeePayerArg {
    #[doc = "Charge fees to the custodial liability (default; sweeps and transfers stay reconciled)."]
    #[default]
    Custodial,
    #[doc = "Keep fees on their original owned and fee-expense accounts."]
    Owner,
}

impl From<FeePayerArg> for CustodialFeePayer {
    fn from(value: FeePayerArg) -> Self {
        match value {
            FeePayerArg::Custodial => Self::Custodial,
            FeePayerArg::Owner => Self::Owner,
        }
    }
}

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams metadata custody set '<EVENT_ID>'\n  clams metadata custody set '<EVENT_ID>' --liability 'Funds Held for Dad' --note 'Holding for Dad' --tag family\n  clams metadata custody set '<EVENT_ID>' --liability 'Funds Held for Dad' --fee-payer owner --dry-run --json\n  clams metadata custody clear '<EVENT_ID>' --yes\n\nClassifies a source event as temporary third-party custody in one atomic edit. Evaluated dynamically across journal rebuilds (including when adding another wallet turns a receipt or send into an internal transfer): owned asset postings map to Third-Party Custody (or a custom subaccount beneath it, excluded from owned lot inventory) and external counterlegs map to Funds Held for Others (or another non-clearing liability account). Original postings remain inspectable."
)]
pub(crate) struct CustodyArgs {
    #[command(subcommand)]
    pub command: CustodyCommand,
}

#[derive(Subcommand)]
pub(crate) enum CustodyCommand {
    #[doc = "Classify a retained source event as third-party custody without reprocessing journals."]
    Set(SetCustodyArgs),
    #[doc = "Clear the third-party custody classification from one source event (including orphans)."]
    Clear(ClearCustodyArgs),
}

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams metadata custody set '<EVENT_ID>' --dry-run\n  clams metadata custody set '<EVENT_ID>' --liability 'Funds Held for Dad' --note 'Holding for Dad'\n  clams metadata custody set '<EVENT_ID>' --liability 'Funds Held for Dad' --fee-payer owner --json\n\nCopy EVENT_ID from `clams journals list`, `clams journals get` or `clams metadata list`. Stores an event-level third-party custody decision evaluated dynamically over the event's current journals: owned asset lines map to `--asset` (default: Third-Party Custody, excluded from owned lot inventory) and external counterlegs map to `--liability` (default: Funds Held for Others). Survives journal rebuilds and wallet-to-wallet transfer reclassifications.\n\nWith `--fee-payer custodial` (the default), fee postings are charged to the custodial liability so sweeps and custodial wallet transfers zero out cleanly without recording someone else's fee as your expense. With `--fee-payer owner`, fee postings remain on their original expense accounts.\n\nJSON returns the resulting event metadata with status (applied, unchanged or dry_run) under schema clams.metadata-custody-set.v1. --dry-run validates and previews without writing. Results go to stdout; errors go to stderr. Exit 0 means applied, unchanged or previewed; 1 means invalid accounts, ineligible event, unknown event or storage failure; 2 means invalid arguments."
)]
pub(crate) struct SetCustodyArgs {
    #[doc = "Retained source event ID from journals list, journals get or metadata list."]
    #[arg(value_name = "EVENT_ID")]
    pub event_id: String,
    #[doc = "Live asset account in the Third-Party Custody subtree, by UUID or exact label (default: Third-Party Custody)."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub asset: Option<String>,
    #[doc = "Live non-clearing liability account, by UUID or exact label (default: Funds Held for Others)."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub liability: Option<String>,
    #[doc = "Who bears fee postings on this event: custodial (default) or owner."]
    #[arg(long, value_enum, default_value_t = FeePayerArg::Custodial, value_name = "PAYER")]
    pub fee_payer: FeePayerArg,
    #[doc = "Optional single-line note attached to the source event in the same transaction."]
    #[arg(long, value_name = "TEXT")]
    pub note: Option<String>,
    #[doc = "Optional normalized tag added to the source event; repeat to add multiple tags."]
    #[arg(long = "tag", value_name = "TAG")]
    pub tags: Vec<String>,
    #[doc = "Validate the edit and print the proposed metadata without writing."]
    #[arg(short = 'n', long)]
    pub dry_run: bool,
}

#[derive(Args)]
#[command(after_help = removal::help(
    "Examples:\n  clams metadata custody clear '<EVENT_ID>' --dry-run\n  clams metadata custody clear '<EVENT_ID>' --yes --json\n\nClears the event-level third-party custody classification from one source event, including orphaned records whose source event is gone. Notes, tags and manual account remaps on the event are preserved. JSON uses schema clams.metadata-custody-clear.v1 with status (applied, unchanged or dry_run) and the resulting event metadata. Results go to stdout; prompts and errors go to stderr. Exit 0 means cleared, unchanged or previewed; 1 means invalid ID, declined confirmation or storage failure; 2 means invalid arguments."
))]
pub(crate) struct ClearCustodyArgs {
    #[doc = "Source event ID, including orphaned event IDs from metadata list --orphaned."]
    #[arg(value_name = "EVENT_ID")]
    pub event_id: String,
    #[command(flatten)]
    pub removal: removal::RemovalArgs,
}
