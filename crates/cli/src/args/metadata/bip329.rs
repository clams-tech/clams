#![doc = "Arguments for importing and exporting BIP-329 wallet transaction labels under `clams metadata bip329`."]

use std::path::PathBuf;

use super::super::{Args, Subcommand};

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams metadata bip329 import labels.jsonl --dry-run\n  clams metadata bip329 import labels.jsonl --overwrite --json\n  clams metadata bip329 export --output labels.jsonl\n  clams metadata bip329 export -o - --connection 'Cold Wallet'\n\nImports and exports BIP-329 JSON Lines (`type: \"tx\"`) mapped to on-chain Bitcoin and Liquid event notes. Non-`tx` BIP-329 records (addresses, outputs, inputs, public keys, xpubs, spscans and unknown future types) are counted and skipped without error."
)]
pub(crate) struct Bip329Args {
    #[command(subcommand)]
    pub command: Bip329Command,
}

#[derive(Subcommand)]
pub(crate) enum Bip329Command {
    #[doc = "Import BIP-329 transaction labels from a JSONL file or stdin (`-`)."]
    Import(Bip329ImportArgs),
    #[doc = "Export attached on-chain transaction notes as BIP-329 JSONL."]
    Export(Bip329ExportArgs),
}

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams metadata bip329 import labels.jsonl --dry-run\n  clams metadata bip329 import labels.jsonl --connection 'Cold Wallet' --json\n  cat labels.jsonl | clams metadata bip329 import - --overwrite --json\n\nReads UTF-8 BIP-329 JSON Lines (up to 64 MiB) from INPUT or standard input (`-`). Blank lines, optional additional BIP-329 fields and unknown future record types are ignored. Only `type: \"tx\"` records with a 64-hex txid and non-empty single-line label are mapped to on-chain Bitcoin or Liquid event notes; optional BIP-329 abbreviated descriptor `origin` values disambiguate multi-account exports against descriptor and xpub wallets, and duplicate `(txid, origin)` records use last-wins semantics. Existing differing notes are preserved unless --overwrite is passed. Malformed JSON, invalid txids, invalid origins or invalid notes fail before writing anything.\n\nJSON uses schema clams.metadata-bip329-import.v1 with status (applied, unchanged or dry_run), total_lines, tx_records, duplicate_tx_lines, matched, applied, unchanged, skipped_existing, unmatched, ambiguous, skipped_empty_label and skipped_unsupported_type. --dry-run (-n) validates and previews counts without writing. Results go to stdout; errors go to stderr. Exit 0 means imported, unchanged or previewed; 1 means read, parse, validation or storage failure; 2 means invalid arguments."
)]
pub(crate) struct Bip329ImportArgs {
    #[doc = "BIP-329 JSONL file path, or `-` to read from standard input."]
    #[arg(value_name = "INPUT")]
    pub input: PathBuf,
    #[doc = "Restrict txid matching to events belonging to this connection UUID or label."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub connection: Option<String>,
    #[doc = "Replace existing differing notes on matched events instead of skipping them."]
    #[arg(long)]
    pub overwrite: bool,
    #[doc = "Validate and preview import counts without writing to the book."]
    #[arg(long, short = 'n')]
    pub dry_run: bool,
}

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams metadata bip329 export --output labels.jsonl\n  clams metadata bip329 export -o labels.jsonl --connection 'Cold Wallet' --tag business --json\n  clams metadata bip329 export -o -\n\nExports attached on-chain Bitcoin and Liquid event notes as deterministic event-ID-ordered BIP-329 JSON Lines (`{\"type\":\"tx\",\"ref\":\"<txid>\",\"label\":\"<note>\"}`, with abbreviated BIP-380 `origin` when an unambiguous BIP-32 wallet origin is known, up to 64 MiB). Attached notes on non-on-chain events (such as Lightning or statement records) are counted in skipped_non_tx. Writing to a file publishes atomically and preserves any replaced file; writing to `-` streams JSONL to stdout and routes the receipt to stderr.\n\nJSON uses schema clams.metadata-bip329-export.v1 with destination, exported_count, skipped_non_tx, file_bytes and preserved_previous. Exit 0 means exported; 1 means invalid filter, destination or storage failure; 2 means invalid arguments."
)]
pub(crate) struct Bip329ExportArgs {
    #[doc = "Output JSONL file path, or `-` to write BIP-329 lines to standard output."]
    #[arg(long, short = 'o', value_name = "FILE")]
    pub output: PathBuf,
    #[doc = "Export only notes attached to events belonging to this connection UUID or label."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub connection: Option<String>,
    #[doc = "Export only events carrying this tag; repeat to require every tag."]
    #[arg(long = "tag", value_name = "TAG")]
    pub tags: Vec<String>,
}
