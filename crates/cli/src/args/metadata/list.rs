#![doc = "Arguments for filtered listing of saved event metadata."]

use clams_engine::api::event_metadata::EventMetadataField;
use clap::ValueEnum;

use super::Args;

#[doc = "Metadata field kinds accepted by `metadata list --has`."]
#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum FieldFilterArg {
    #[doc = "Events carrying a note."]
    Note,
    #[doc = "Events carrying at least one tag."]
    Tag,
    #[doc = "Events marked excluded from reports."]
    Excluded,
    #[doc = "Events carrying a manual BTC-fiat rate override."]
    Rate,
    #[doc = "Events carrying a tax treatment override."]
    Treatment,
    #[doc = "Events carrying an event-level third-party custody classification."]
    Custody,
    #[doc = "Events carrying at least one posting-line account remap."]
    Account,
}

impl From<FieldFilterArg> for EventMetadataField {
    fn from(value: FieldFilterArg) -> Self {
        match value {
            FieldFilterArg::Note => Self::Note,
            FieldFilterArg::Tag => Self::Tag,
            FieldFilterArg::Excluded => Self::Excluded,
            FieldFilterArg::Rate => Self::Rate,
            FieldFilterArg::Treatment => Self::Treatment,
            FieldFilterArg::Custody => Self::Custody,
            FieldFilterArg::Account => Self::Account,
        }
    }
}

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams metadata list\n  clams metadata list --orphaned\n  clams metadata list --tag business --has rate\n  clams metadata list --connection 'My wallet' --limit 50 --json\n\nLists events that carry saved user metadata (notes, tags, exclusion, manual rates, tax treatments or account remaps) in event-ID order. --orphaned shows only records whose source event is no longer in the book; --attached shows only records matching a retained journal, statement head or accounting issue. Every page returns up to --limit matching records.\n\nWhen journals are stale, attachment status reflects the last published generation; run clams journals process first to see newly orphaned metadata from deleted connections. JSON uses schema clams.metadata-list.v1 with items[], counts (total, attached, orphaned), journals_stale and next. Pass next unchanged as --cursor; restart without --cursor after a change. Results go to stdout; notices and errors go to stderr. Exit 0 includes empty pages; 1 means invalid values, cursor or storage failure; 2 means invalid flags."
)]
pub(crate) struct ListArgs {
    #[doc = "Show only orphaned metadata whose source event is no longer retained."]
    #[arg(long, conflicts_with = "attached")]
    pub orphaned: bool,
    #[doc = "Show only metadata attached to a retained source event."]
    #[arg(long, conflicts_with = "orphaned")]
    pub attached: bool,
    #[doc = "Require every supplied tag; repeat as needed."]
    #[arg(long = "tag", value_name = "TAG")]
    pub tags: Vec<String>,
    #[doc = "Require every supplied metadata field to be present; repeat as needed."]
    #[arg(long = "has", value_enum, value_name = "FIELD")]
    pub fields: Vec<FieldFilterArg>,
    #[doc = "Keep metadata attached to this connection UUID or label (case-insensitive when unambiguous)."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub connection: Option<String>,
    #[doc = "Case-insensitive substring that the event note must contain."]
    #[arg(long, value_name = "TEXT")]
    pub note_contains: Option<String>,
    #[doc = "Maximum matching records returned in this page; 1 through 1000."]
    #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(u32).range(1..=1000), value_name = "N")]
    pub limit: u32,
    #[doc = "Opaque continuation token returned as next by the preceding JSON page."]
    #[arg(long)]
    pub cursor: Option<String>,
}
