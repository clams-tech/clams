#![doc = "Arguments for setting and clearing event metadata fields atomically."]

use clap::ValueEnum;

use super::super::{Args, removal};

#[doc = "Kind of user-declared tax treatment."]
#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum TreatmentKindArg {
    #[doc = "Disposal removes inventory with zero realized gain or loss."]
    NonRealization,
    #[doc = "Disposal settles at zero proceeds, realizing a loss equal to basis."]
    WriteOff,
    #[doc = "Acquisition carries a donor/transferor basis and holding-period start date."]
    CarryoverBasis,
}

#[derive(Args)]
#[command(group(clap::ArgGroup::new("metadata_set_fields").required(true).multiple(true).args([
    "note", "tags", "exclude", "rate", "treatment"
])))]
#[command(
    after_help = "Examples:\n  clams metadata set '<EVENT_ID>' --note 'Paid invoice 42' --tag business --tag q3\n  clams metadata set '<EVENT_ID>' --rate 65000.25 --fiat USD --dry-run --json\n  clams metadata set '<EVENT_ID>' --exclude\n  clams metadata set '<EVENT_ID>' --treatment carryover-basis --basis 12000.00 --fiat USD --acquired-at 2023-01-15T00:00:00Z --loss-basis 9500.00\n\nCopy EVENT_ID from journals list, journals get or journals issues list. All supplied fields commit together in one transaction without reprocessing journals and apply to every journal produced by this event. Omitted fields are preserved. Tags are trimmed and lowercased, nonempty, at most 256 UTF-8 bytes, with no comma or control characters. Repeating existing values reports unchanged and writes nothing.\n\nUse `clams metadata account set` to remap a posting line's account. Use `clams metadata clear` to remove fields or un-exclude an event. JSON uses schema clams.metadata-set.v1 with status (applied, unchanged or dry_run) and the complete event metadata. --dry-run validates and previews without writing. Results go to stdout; errors go to stderr. Exit 0 means applied, unchanged or previewed; 1 means invalid values, unknown event or storage failure; 2 means invalid arguments."
)]
pub(crate) struct SetArgs {
    #[doc = "Retained source event ID from journals list, journals get or journals issues list."]
    #[arg(value_name = "EVENT_ID")]
    pub event_id: String,
    #[doc = "Single-line note text."]
    #[arg(long, value_name = "TEXT")]
    pub note: Option<String>,
    #[doc = "Attach a normalized tag (trimmed and lowercased); repeat to add multiple tags."]
    #[arg(long = "tag", value_name = "TAG")]
    pub tags: Vec<String>,
    #[doc = "Exclude every journal from this event from reports (for spam, dust or duplicate/out-of-scope records); use `metadata custody set` for funds held on behalf of others."]
    #[arg(long)]
    pub exclude: bool,
    #[doc = "Positive plain decimal fiat units per BTC for lot valuation; no exponent or float."]
    #[arg(long, value_name = "PRICE")]
    pub rate: Option<String>,
    #[doc = "Quote fiat currency code for --rate or --treatment carryover-basis; defaults to reporting fiat."]
    #[arg(long, value_name = "CODE")]
    pub fiat: Option<String>,
    #[doc = "Tax treatment override for acquisitions or disposals from this event."]
    #[arg(long, value_enum, value_name = "KIND")]
    pub treatment: Option<TreatmentKindArg>,
    #[doc = "Non-negative total carryover basis in quote fiat (required for --treatment carryover-basis)."]
    #[arg(long, value_name = "AMOUNT", requires = "treatment")]
    pub basis: Option<String>,
    #[doc = "RFC 3339 original acquisition timestamp for carryover-basis holding-period tracking."]
    #[arg(long, value_name = "RFC3339", requires = "treatment")]
    pub acquired_at: Option<String>,
    #[doc = "Optional FMV loss-basis floor (IRC s.1015) no greater than --basis (carryover-basis only)."]
    #[arg(long, value_name = "AMOUNT", requires = "treatment")]
    pub loss_basis: Option<String>,
    #[doc = "Validate the edit and print the proposed metadata without writing."]
    #[arg(short = 'n', long)]
    pub dry_run: bool,
}

#[derive(Args)]
pub(crate) struct ClearAnnotationFlags {
    #[doc = "Clear the event note."]
    #[arg(long)]
    pub note: bool,
    #[doc = "Clear the report exclusion flag so this event's journals are included in reports."]
    #[arg(long)]
    pub excluded: bool,
    #[doc = "Clear the manual BTC-fiat rate override."]
    #[arg(long)]
    pub rate: bool,
}

#[derive(Args)]
pub(crate) struct ClearClassificationFlags {
    #[doc = "Clear the tax treatment override."]
    #[arg(long)]
    pub treatment: bool,
    #[doc = "Clear the event-level third-party custody classification."]
    #[arg(long)]
    pub custody: bool,
    #[doc = "Clear every posting-line account remap on this event (works on orphans)."]
    #[arg(long, conflicts_with = "accounts")]
    pub all_accounts: bool,
}

#[derive(Args)]
#[command(group(clap::ArgGroup::new("metadata_clear_fields").required(true).multiple(true).args([
    "all", "note", "tags", "excluded", "rate", "treatment", "custody", "accounts", "all_accounts"
])))]
#[command(after_help = removal::help(
    "Examples:\n  clams metadata clear '<EVENT_ID>' --note --tag old\n  clams metadata clear '<EVENT_ID>' --excluded --yes\n  clams metadata clear '<EVENT_ID>' --custody --yes\n  clams metadata clear '<EVENT_ID>' --account '<JOURNAL_ID>=<LINE_ID>' --yes\n  clams metadata clear '<EVENT_ID>' --all --dry-run\n\nClears the requested fields from one event, including orphaned records whose source event is gone. --all clears every saved field (note, tags, excluded, rate, treatment, custody and all account remaps) in one edit. When no fields remain, the empty metadata record is removed. JSON uses schema clams.metadata-clear.v1 with status (applied, unchanged or dry_run) and the resulting metadata. Results go to stdout; prompts and errors go to stderr. Exit 0 means cleared, unchanged or previewed; 1 means invalid values, declined confirmation or storage failure; 2 means invalid arguments."
))]
pub(crate) struct ClearArgs {
    #[doc = "Source event ID, including orphaned event IDs from metadata list --orphaned."]
    #[arg(value_name = "EVENT_ID")]
    pub event_id: String,
    #[doc = "Clear every metadata field on this event (note, tags, excluded, rate, treatment, custody, accounts)."]
    #[arg(
        long,
        conflicts_with_all = ["note", "tags", "excluded", "rate", "treatment", "custody", "accounts", "all_accounts"]
    )]
    pub all: bool,
    #[doc = "Remove one tag from this event; repeat to remove multiple tags."]
    #[arg(long = "tag", value_name = "TAG")]
    pub tags: Vec<String>,
    #[command(flatten)]
    pub annotations: ClearAnnotationFlags,
    #[command(flatten)]
    pub classifications: ClearClassificationFlags,
    #[doc = "Clear one posting-line account remap named as `JOURNAL_ID=LINE_ID` (works on orphans); repeat as needed."]
    #[arg(
        long = "account",
        value_name = "JOURNAL_ID=LINE_ID",
        conflicts_with = "all_accounts"
    )]
    pub accounts: Vec<String>,
    #[command(flatten)]
    pub removal: removal::RemovalArgs,
}
