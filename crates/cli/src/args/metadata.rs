#![doc = "Arguments for inspecting, setting, clearing and pruning event metadata, account remaps and tags."]

pub(crate) mod account;
pub(crate) mod bip329;
pub(crate) mod custody;
pub(crate) mod edit;
pub(crate) mod list;
pub(crate) mod tag;

use super::{Args, Subcommand, removal};

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams metadata list\n  clams metadata list --orphaned\n  clams metadata get '<EVENT_ID>'\n  clams metadata set '<EVENT_ID>' --note 'Invoice 42' --tag business\n  clams metadata account remap --from-account 'Uncategorized Income' --to-account 'Mining Income' --connection miner --dry-run\n  clams metadata custody set '<EVENT_ID>' --liability 'Funds Held for Others'\n  clams metadata clear '<EVENT_ID>' --all --dry-run\n  clams metadata prune --dry-run\n  clams metadata tag list\n  clams metadata bip329 import labels.jsonl --dry-run\n  clams metadata bip329 export --output labels.jsonl\n\nManages user-authored metadata attached to source events: notes, tags, report exclusion, manual BTC-fiat rates, tax treatments, third-party custody classifications and posting account remaps. Metadata survives journal rebuilds and connection deletions; inspect metadata whose source event is gone with `clams metadata list --orphaned`."
)]
pub(crate) struct MetadataArgs {
    #[command(subcommand)]
    pub command: MetadataCommand,
}

#[derive(Subcommand)]
pub(crate) enum MetadataCommand {
    #[doc = "List saved event metadata, optionally filtered by status, tag, field or connection."]
    List(list::ListArgs),
    #[doc = "Show all saved metadata and journal associations for one event, attached or orphaned."]
    Get(GetArgs),
    #[doc = "Add or update one or more metadata fields on a retained source event in one edit."]
    Set(Box<edit::SetArgs>),
    #[doc = "Clear specific metadata fields, or all metadata, from one event (including orphans)."]
    Clear(edit::ClearArgs),
    #[doc = "Delete all orphaned event metadata after verifying that journals are fresh."]
    Prune(PruneArgs),
    #[doc = "Set, clear or bulk-remap posting-line account classifications."]
    Account(account::AccountArgs),
    #[doc = "Classify or clear a source event as third-party custody."]
    Custody(custody::CustodyArgs),
    #[doc = "List, rename or delete tags across every event in the book."]
    Tag(tag::TagArgs),
    #[doc = "Import or export BIP-329 wallet transaction labels as JSONL."]
    Bip329(bip329::Bip329Args),
}

#[derive(Args)]
#[command(
    after_help = "Example:\n  clams metadata get '<EVENT_ID>'\n  clams metadata get '<EVENT_ID>' --json\n\nCopy EVENT_ID from journals list, journals get, journals issues list or metadata list. Works for attached events, review events without journals, and orphaned metadata records. JSON uses schema clams.metadata-get.v1 with event_id, status (attached or orphaned), journals_stale, journal_ids, revision, tags, note, excluded, btc_fiat_override, tax_treatment, custody and account_adjustments. Results go to stdout; notices and errors go to stderr. Exit 0 means found; 1 means no saved metadata or retained event exists for EVENT_ID, or a storage failure; 2 means invalid arguments."
)]
pub(crate) struct GetArgs {
    #[doc = "Source event ID from journals list, journals get or metadata list."]
    #[arg(value_name = "EVENT_ID")]
    pub event_id: String,
}

#[derive(Args)]
#[command(after_help = removal::help(
    "Examples:\n  clams metadata prune --dry-run\n  clams metadata prune --yes --json\n\nDeletes every orphaned event metadata record (notes, tags, exclusions, manual rates, tax treatments and account remaps whose source event is no longer in the book). Requires a fresh journal generation so metadata waiting to reattach after a sync or restore is never removed accidentally; run clams journals process first when journals are stale. JSON uses schema clams.metadata-prune.v1 with status (applied, unchanged or dry_run), removed_count, removed[] and root_revision. Results go to stdout; prompts and errors go to stderr. Exit 0 means pruned, unchanged or previewed; 1 means stale/missing journals, declined confirmation or storage failure; 2 means invalid arguments."
))]
pub(crate) struct PruneArgs {
    #[command(flatten)]
    pub removal: removal::RemovalArgs,
}
