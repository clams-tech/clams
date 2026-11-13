#![doc = "Arguments for book-wide tag renames, deletions and paged inspection."]

use super::{Args, Subcommand, removal};

#[derive(Args)]
pub(crate) struct TagArgs {
    #[command(subcommand)]
    pub command: TagCommand,
}

#[derive(Subcommand)]
pub(crate) enum TagCommand {
    #[doc = "Rename a tag on every event that carries it, merging into an existing tag."]
    Rename(RenameTagArgs),
    #[doc = "Delete a tag from every event that carries it, including stored orphans."]
    Delete(DeleteTagArgs),
    #[doc = "List one page of tags in use with their source-event membership counts."]
    #[command(after_help = r#"Examples:
  clams-cli tag list
  clams-cli tag list --limit 25 --json
  clams-cli tag list --limit 25 --cursor '<NEXT_JSON>' --json

Tags are created by attaching text to events. Counts include tagged review events without journals and stored orphan memberships. One event counts once even if it produces several journals; removing the final membership removes the tag from this listing.

Returns one page in tag order. JSON uses schema clams.tag-list.v1 with tags[].tag, tags[].record_count and next. Use tag get --tag TAG to inspect memberships. Copy the entire next object as one quoted JSON value to --cursor; next=null means the last page. Cursors belong to one book, query and committed state. After a change, restart without --cursor.

Requires an existing book. Reads local annotations without syncing or processing journals. Results go to stdout and errors to stderr. Exit 0 includes an empty page, exit 1 means invalid values, cursor or storage failure, and exit 2 means invalid flags."#)]
    List(TagPageArgs),
    #[doc = "Inspect one page of a tag's events, including review events, orphans and associated journal IDs."]
    Get(GetTagArgs),
    #[doc = "List one scan page of stored tags and notes whose event has no retained evidence."]
    #[command(after_help = r#"Examples:
  clams-cli tag orphans --json
  clams-cli tag orphans --limit 25 --cursor '<NEXT_JSON>' --json

An orphan has no retained statement head, accounting issue or journal origin. A retained review event without a journal is not an orphan. This lists stored annotations, including records that carry only a note. Use event tag remove --event-id EVENT_ID --tag TAG or event note delete --event-id EVENT_ID to clean up their memberships or notes.

--limit bounds metadata records examined, not orphan matches. JSON uses schema clams.tag-orphans.v1 with orphaned[], scanned and next. A scan page can contain no orphans and still have next; continue until next=null. Pass the entire next object as one quoted --cursor argument. Cursors belong to one book, query and committed state; restart without --cursor after a change.

Requires an existing book and writes nothing. Results go to stdout and errors to stderr. Exit 0 includes empty pages, exit 1 means invalid values, cursor or storage failure, and exit 2 means invalid flags."#)]
    Orphans(TagPageArgs),
}

#[derive(Args)]
#[command(after_help = removal::help(r#"Examples:
  clams-cli tag rename --from busines --to business --dry-run
  clams-cli tag rename --from 'client work' --to clients --yes --json

Both tags are trimmed and lowercased as by event tag add. Every event carrying the --from tag, including stored orphans, carries the --to tag instead, and every journal from those events follows. An event that already carries the --to tag keeps one membership and counts as merged. Journals need no reprocessing.

The edit is one transaction: it applies to every event or to none. Renaming a tag no event carries, or renaming a tag to itself, is unchanged and writes nothing.

JSON uses schema clams.tag-rename.v1 with status (applied or unchanged), from, to, events and merged. --dry-run performs the same edit, reports the same counts with status=dry_run, dry_run=true and would_change, and writes nothing.

Requires an existing book. Results go to stdout; prompts and errors go to stderr. Exit 0 means success, including unchanged edits; exit 1 means invalid text, declined confirmation or storage failure; exit 2 means invalid flags."#))]
pub(crate) struct RenameTagArgs {
    #[doc = "Tag whose memberships move."]
    #[arg(long, value_name = "TAG")]
    pub from: String,
    #[doc = "Tag the memberships move to; no comma or control characters."]
    #[arg(long, value_name = "TAG")]
    pub to: String,
    #[command(flatten)]
    pub removal: removal::RemovalArgs,
}

#[derive(Args)]
#[command(after_help = removal::help(r#"Examples:
  clams-cli tag delete --tag obsolete --dry-run
  clams-cli tag delete --tag obsolete --yes --json

TAG is normalized exactly as event tag add. The tag is removed from every event carrying it, including stored orphans, and from every journal of those events. Other tags, notes and decisions on those events stay. Use event tag remove --event-id EVENT_ID --tag TAG to remove one membership.

The edit is one transaction. Deleting a tag no event carries is unchanged and writes nothing.

JSON uses schema clams.tag-delete.v1 with status (applied or unchanged), tag and events. --dry-run reports the same count with status=dry_run, dry_run=true and would_change, and writes nothing.

Requires an existing book. Results go to stdout; prompts and errors go to stderr. Exit 0 means success, including unchanged edits; exit 1 means invalid text, declined confirmation or storage failure; exit 2 means invalid flags."#))]
pub(crate) struct DeleteTagArgs {
    #[doc = "Tag to remove from every event."]
    #[arg(long, value_name = "TAG")]
    pub tag: String,
    #[command(flatten)]
    pub removal: removal::RemovalArgs,
}

#[derive(Args)]
pub(crate) struct TagPageArgs {
    #[doc = "Maximum items per page, or records scanned for orphans; 1 through 1000."]
    #[arg(long, default_value_t = 100)]
    pub limit: u32,
    #[doc = "Entire next object from the preceding JSON page, quoted as one argument."]
    #[arg(long)]
    pub cursor: Option<String>,
}

#[derive(Args)]
#[command(after_help = r#"Examples:
  clams-cli tag get --tag tax
  clams-cli tag get --tag 'Client Work' --limit 25 --json
  clams-cli tag get --tag tax --limit 25 --cursor '<NEXT_JSON>' --json

TAG is normalized exactly as event tag add. Returns event memberships in event-ID order, including review events without journals and stored orphans. Each event appears once with all associated journal IDs. Associations describe the last published generation; this command does not require fresh journals or run processing. JSON uses schema clams.tag-get.v1 with tag, events[].event_id, events[].retained, events[].journal_ids, generation and next. A tag with no memberships returns an empty page.

--limit counts events rather than journals. If one event's complete journal-ID list exceeds the existing page-byte allowance, the command fails instead of truncating it. next=null means the last page. Pass the entire next object as one quoted --cursor value; it belongs to one book, normalized tag and committed state. Restart without --cursor after a change.

Requires an existing book and writes nothing. Results go to stdout and errors to stderr. Exit 0 includes empty pages, exit 1 means invalid values, cursor or storage failure, and exit 2 means invalid flags."#)]
pub(crate) struct GetTagArgs {
    #[doc = "Tag text whose source-event memberships to inspect."]
    #[arg(long, value_name = "TAG")]
    pub tag: String,
    #[command(flatten)]
    pub page: TagPageArgs,
}
