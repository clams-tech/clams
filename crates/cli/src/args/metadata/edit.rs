#![doc = "Arguments for setting and clearing event metadata fields atomically."]

use clap::ValueEnum;

use super::super::{Args, removal};
use super::list::FieldFilterArg;
use crate::args::journals::{ExcludedFilterArg, JournalCriteria};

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
pub(crate) struct BulkMetadataFilters {
    #[doc = "Inclusive RFC 3339 or YYYY-MM-DD lower timestamp bound (bulk mode)."]
    #[arg(long, value_name = "TIMESTAMP", conflicts_with = "event_id")]
    pub from: Option<String>,
    #[doc = "Exclusive RFC 3339 or YYYY-MM-DD upper timestamp bound (bulk mode)."]
    #[arg(long, value_name = "TIMESTAMP", conflicts_with = "event_id")]
    pub to: Option<String>,
    #[doc = "Match journals posting to this connection UUID or label (bulk filter, or disambiguates a payment hash/txid)."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub connection: Option<String>,
    #[doc = "Match journals posting to this effective account UUID or exact label (bulk mode)."]
    #[arg(long, value_name = "UUID_OR_LABEL", conflicts_with = "event_id")]
    pub account: Option<String>,
    #[doc = "Match exact stored journal kind (bulk mode)."]
    #[arg(long, conflicts_with = "event_id")]
    pub kind: Option<String>,
    #[doc = "Match journals posting in any supplied asset code or UUID (bulk mode); repeat as needed."]
    #[arg(
        long = "asset",
        value_name = "CODE_OR_UUID",
        conflicts_with = "event_id"
    )]
    pub assets: Vec<String>,
    #[doc = "Require every supplied existing source-event tag (AND, bulk mode); repeat as needed."]
    #[arg(long = "match-tag", value_name = "TAG", conflicts_with = "event_id")]
    pub match_tags: Vec<String>,
    #[doc = "Require at least one supplied existing source-event tag (OR, bulk mode); repeat as needed."]
    #[arg(
        long = "match-tag-any",
        value_name = "TAG",
        conflicts_with = "event_id"
    )]
    pub match_tags_any: Vec<String>,
    #[doc = "Require every supplied metadata field to be present (bulk mode); repeat as needed."]
    #[arg(
        long = "has",
        value_enum,
        value_name = "FIELD",
        conflicts_with = "event_id"
    )]
    pub has_fields: Vec<FieldFilterArg>,
    #[doc = "Case-insensitive substring of the existing source-event note (bulk mode)."]
    #[arg(long, conflicts_with = "event_id")]
    pub note_contains: Option<String>,
    #[doc = "Case-insensitive substring matching event ID, journal ID, note or tags (bulk mode)."]
    #[arg(long, value_name = "TEXT", conflicts_with = "event_id")]
    pub search: Option<String>,
    #[doc = "Require at least one posting with native amount >= DECIMAL (bulk mode)."]
    #[arg(long, value_name = "DECIMAL", conflicts_with = "event_id")]
    pub min_amount: Option<String>,
    #[doc = "Require at least one posting with native amount <= DECIMAL (bulk mode)."]
    #[arg(long, value_name = "DECIMAL", conflicts_with = "event_id")]
    pub max_amount: Option<String>,
    #[doc = "Whether to include, exclude or show only excluded journals (bulk mode)."]
    #[arg(
        long,
        value_enum,
        default_value_t = ExcludedFilterArg::Include,
        conflicts_with = "event_id"
    )]
    pub excluded: ExcludedFilterArg,
}

impl BulkMetadataFilters {
    #[doc = "Whether the caller supplied at least one bulk-selection filter."]
    pub(crate) fn any_active(&self) -> bool {
        self.from.is_some()
            || self.to.is_some()
            || self.connection.is_some()
            || self.account.is_some()
            || self.kind.is_some()
            || !self.assets.is_empty()
            || !self.match_tags.is_empty()
            || !self.match_tags_any.is_empty()
            || !self.has_fields.is_empty()
            || self.note_contains.is_some()
            || self.search.is_some()
            || self.min_amount.is_some()
            || self.max_amount.is_some()
            || !matches!(self.excluded, ExcludedFilterArg::Include)
    }

    #[doc = "Converts bulk metadata filter flags into shared `JournalCriteria`."]
    pub(crate) fn to_journal_criteria(&self) -> JournalCriteria {
        JournalCriteria {
            from: self.from.clone(),
            to: self.to.clone(),
            connection: self.connection.clone(),
            kind: self.kind.clone(),
            exclude_kinds: Vec::new(),
            assets: self.assets.clone(),
            tags: self.match_tags.clone(),
            tags_any: self.match_tags_any.clone(),
            has_fields: self.has_fields.clone(),
            event_id: None,
            note_contains: self.note_contains.clone(),
            search: self.search.clone(),
            min_amount: self.min_amount.clone(),
            max_amount: self.max_amount.clone(),
        }
    }
}

#[derive(Args)]
#[command(group(clap::ArgGroup::new("metadata_set_fields").required(true).multiple(true).args([
    "note", "tags", "remove_tags", "exclude", "include", "rate", "treatment"
])))]
#[command(
    after_help = "Examples:\n  clams metadata set '<EVENT_ID_OR_JOURNAL_ID_OR_TXID>' --note 'Paid invoice 42' --tag business --tag q3\n  clams metadata set '<EVENT_ID>' --rate 65000.25 --fiat USD --dry-run --json\n  clams metadata set '<EVENT_ID>' --exclude\n  clams metadata set --account 'Sales Revenue' --from 2026-01-01 --tag revenue --dry-run --json\n  clams metadata set --connection 'Alby Hub' --kind payment --note 'Operating payment' --tag opex\n\nAccepts an event ID, journal ID or unique 64-hex txid/payment hash for single-event edits, OR omit the positional ID and pass journal filter flags (--from, --to, --connection, --account, --kind, --asset, --match-tag, --search, --min-amount, --max-amount) to bulk-apply the edits to every matching event. All supplied fields commit without reprocessing journals and apply to every journal produced by each event. Omitted fields are preserved. Tags are trimmed and lowercased, nonempty, at most 256 UTF-8 bytes, with no comma or control characters. Repeating existing values reports unchanged and writes nothing.\n\nUse `clams metadata account set` or `remap` to remap posting accounts. Use `clams metadata clear` to clear fields on one event. Single-event JSON uses schema clams.metadata-set.v1; bulk JSON uses schema clams.metadata-set-bulk.v1. --dry-run validates and previews without writing. Results go to stdout; errors go to stderr. Exit 0 means applied, unchanged or previewed; 1 means invalid values, unknown/ambiguous event or storage failure; 2 means invalid arguments."
)]
pub(crate) struct SetArgs {
    #[doc = "Event ID, journal ID, or unique 64-hex txid/payment hash; omit to bulk-edit events matching filter flags."]
    #[arg(value_name = "EVENT_ID")]
    pub event_id: Option<String>,
    #[doc = "Single-line note text."]
    #[arg(long, value_name = "TEXT")]
    pub note: Option<String>,
    #[doc = "Attach a normalized tag (trimmed and lowercased); repeat to add multiple tags."]
    #[arg(long = "tag", value_name = "TAG")]
    pub tags: Vec<String>,
    #[doc = "Remove a tag from matching event(s); repeat to remove multiple tags."]
    #[arg(long = "remove-tag", value_name = "TAG")]
    pub remove_tags: Vec<String>,
    #[doc = "Exclude every journal from matching event(s) from reports; use `metadata custody set` for third-party funds."]
    #[arg(long, conflicts_with = "include")]
    pub exclude: bool,
    #[doc = "Re-include previously excluded event(s) in reports."]
    #[arg(long, conflicts_with = "exclude")]
    pub include: bool,
    #[doc = "Positive plain decimal fiat units per BTC for lot valuation; no exponent or float."]
    #[arg(long, value_name = "PRICE")]
    pub rate: Option<String>,
    #[doc = "Quote fiat currency code for --rate or --treatment carryover-basis; defaults to reporting fiat."]
    #[arg(long, value_name = "CODE")]
    pub fiat: Option<String>,
    #[doc = "Tax treatment override for acquisitions or disposals from matching event(s)."]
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
    #[command(flatten)]
    pub filters: BulkMetadataFilters,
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
    pub exclude: bool,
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
    "all", "note", "tags", "exclude", "rate", "treatment", "custody", "accounts", "all_accounts"
])))]
#[command(after_help = removal::help(
    "Examples:\n  clams metadata clear '<EVENT_ID>' --note --tag old\n  clams metadata clear '<EVENT_ID>' --exclude --yes\n  clams metadata clear '<EVENT_ID>' --custody --yes\n  clams metadata clear '<EVENT_ID>' --account '<JOURNAL_ID>=<LINE_ID>' --yes\n  clams metadata clear '<EVENT_ID>' --all --dry-run\n\nClears the requested fields from one event, including orphaned records whose source event is gone. --all clears every saved field (note, tags, excluded, rate, treatment, custody and all account remaps) in one edit. When no fields remain, the empty metadata record is removed. JSON uses schema clams.metadata-clear.v1 with status (applied, unchanged or dry_run) and the resulting metadata. Results go to stdout; prompts and errors go to stderr. Exit 0 means cleared, unchanged or previewed; 1 means invalid values, declined confirmation or storage failure; 2 means invalid arguments."
))]
pub(crate) struct ClearArgs {
    #[doc = "Source event ID, including orphaned event IDs from metadata list --orphaned."]
    #[arg(value_name = "EVENT_ID")]
    pub event_id: String,
    #[doc = "Clear every metadata field on this event (note, tags, excluded, rate, treatment, custody, accounts)."]
    #[arg(
        long,
        conflicts_with_all = ["note", "tags", "exclude", "rate", "treatment", "custody", "accounts", "all_accounts"]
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
