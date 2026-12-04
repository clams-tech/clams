#![doc = "Arguments for book-wide tag listing, renaming and deletion under `clams metadata tag`."]

use super::super::{Args, Subcommand, removal};

#[derive(Args)]
pub(crate) struct TagArgs {
    #[command(subcommand)]
    pub command: TagCommand,
}

#[derive(Subcommand)]
pub(crate) enum TagCommand {
    #[doc = "List one page of tags in use with total and orphaned event counts."]
    #[command(after_help = r#"Examples:
  clams metadata tag list
  clams metadata tag list --limit 25 --json
  clams metadata tag list --limit 25 --cursor '<next>' --json

Tags are created implicitly when attached to an event with `clams metadata set <EVENT_ID> --tag TAG`. Removing the final membership removes the tag from this listing. Use `clams metadata list --tag TAG` to inspect the events carrying a tag.

Returns one page in tag order. JSON uses schema clams.metadata-tag-list.v1 with items[].tag, items[].record_count, items[].orphaned_count and next. Pass the opaque next token to --cursor; next=null means the last page. Cursors belong to one book, query and committed state; restart without --cursor after a change.

Requires an existing book. Reads local metadata without syncing or processing journals. Results go to stdout and errors to stderr. Exit 0 includes an empty page, exit 1 means invalid values, cursor or storage failure, and exit 2 means invalid flags."#)]
    List(TagPageArgs),
    #[doc = "Rename a tag on every event that carries it, merging into an existing tag."]
    Rename(RenameTagArgs),
    #[doc = "Delete a tag from every event that carries it, including orphaned records."]
    Delete(DeleteTagArgs),
}

#[derive(Args)]
#[command(after_help = removal::help(r#"Examples:
  clams metadata tag rename busines business --dry-run
  clams metadata tag rename 'client work' clients --yes --json

Both tags are trimmed and lowercased as by `clams metadata set --tag`. Every event carrying FROM, including orphaned metadata records, carries TO instead, and every journal from those events follows. An event that already carries TO keeps one membership and counts as merged. Journals need no reprocessing.

The edit is one transaction: it applies to every event or to none. Renaming a tag no event carries, or renaming a tag to itself, is unchanged and writes nothing.

JSON uses schema clams.metadata-tag-rename.v1 with status (applied, unchanged or dry_run), from, to, events and merged. Results go to stdout; prompts and errors go to stderr. Exit 0 means success, including unchanged edits; exit 1 means invalid text, declined confirmation or storage failure; exit 2 means invalid flags."#))]
pub(crate) struct RenameTagArgs {
    #[doc = "Tag whose memberships move."]
    #[arg(value_name = "FROM")]
    pub from: String,
    #[doc = "Tag the memberships move to; no comma or control characters."]
    #[arg(value_name = "TO")]
    pub to: String,
    #[command(flatten)]
    pub removal: removal::RemovalArgs,
}

#[derive(Args)]
#[command(after_help = removal::help(r#"Examples:
  clams metadata tag delete obsolete --dry-run
  clams metadata tag delete obsolete --yes --json

TAG is normalized as by `clams metadata set --tag`. The tag is removed from every event carrying it, including orphaned records, and from every journal of those events. Other tags, notes and overrides on those events stay; events with no remaining metadata are cleaned up. Use `clams metadata clear <EVENT_ID> --tag TAG` to remove one membership.

The edit is one transaction. Deleting a tag no event carries is unchanged and writes nothing.

JSON uses schema clams.metadata-tag-delete.v1 with status (applied, unchanged or dry_run), tag and events. Results go to stdout; prompts and errors go to stderr. Exit 0 means success, including unchanged edits; exit 1 means invalid text, declined confirmation or storage failure; exit 2 means invalid flags."#))]
pub(crate) struct DeleteTagArgs {
    #[doc = "Tag to remove from every event."]
    #[arg(value_name = "TAG")]
    pub tag: String,
    #[command(flatten)]
    pub removal: removal::RemovalArgs,
}

#[derive(Args)]
pub(crate) struct TagPageArgs {
    #[doc = "Maximum tags per page; 1 through 1000."]
    #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(u32).range(1..=1000), value_name = "N")]
    pub limit: u32,
    #[doc = "Opaque continuation token returned as next by the preceding JSON page."]
    #[arg(long)]
    pub cursor: Option<String>,
}
