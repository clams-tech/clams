#![doc = r" Arguments of the onchain commands."]

use super::{Args, Subcommand, ValueEnum, removal};

#[derive(Args)]
pub(crate) struct OnchainArgs {
    #[command(subcommand)]
    pub command: OnchainCommand,
}

#[derive(Subcommand)]
pub(crate) enum OnchainCommand {
    #[doc = r" Register a Bitcoin or Liquid Electrum, Bitcoin Core RPC, or Esplora source."]
    Add(AddArgs),
    #[doc = r" List registered onchain sources from one committed root view."]
    List(ListArgs),
    #[doc = "Show the saved endpoint and settings of an onchain source by UUID or exact label."]
    Get(GetArgs),
    #[doc = "Update supplied settings of an onchain source; --dry-run writes nothing."]
    Update(UpdateArgs),
    #[doc = r" Delete an onchain source; `--dry-run` writes nothing."]
    Delete(DeleteArgs),
}

#[derive(Args)]
#[command(after_help = r#"Examples:
  clams onchain add --kind electrum --label "Local Electrum" --url tcp://127.0.0.1:50301
  clams onchain add --kind electrum --label "Home node" --url ssl://node.local:50002 --trust
  clams onchain add --kind bitcoin-rpc --label "Local Core" --url http://127.0.0.1:18743 --cookie ./bitcoin.cookie
  clams onchain add --kind esplora --label "Local Esplora" --url http://127.0.0.1:3000 --timeout-seconds 20
  clams onchain add --chain liquid --kind electrum --label "Liquid Electrum" --url tcp://127.0.0.1:60401

Saves a reusable backend configuration. For ssl:// Electrum and https:// Esplora, use --trust to pin the first certificate presented by the endpoint without a prompt. Use it only when you trust the endpoint and network during setup. This makes a TLS connection without sending any wallet data. For a private CA, use --ca-file FILE to add a PEM root without contacting the backend. Public certificate authorities are the default. Only --trust contacts the backend. Configure a wallet connection separately to use the returned source_id; connection update --help lists the connection kinds.

--chain defaults to bitcoin. Address, xpub, descriptor and Lightning node connections accept only bitcoin sources; liquid-descriptor connections accept only liquid sources. A liquid source must be electrum or esplora. The chain stays fixed after registration.

For bitcoin-rpc, registration saves the cookie-file path without reading the file. The cookie is read when the source is used. Electrum and Esplora reject --cookie.

Each source receives a generated UUID, printed as source_id. Use onchain update UUID --label LABEL to change an existing source.

JSON uses schema clams.onchain-add.v1 with source_id, kind, timeout_seconds, revision, root_revision and status=applied. Results go to stdout; errors go to stderr. Exit 0 means registration succeeded, exit 1 means validation or storage failed, and exit 2 means invalid command arguments."#)]
pub(crate) struct AddArgs {
    #[doc = r" Chain the backend serves."]
    #[arg(long, value_enum, default_value = "bitcoin")]
    pub chain: Chain,
    #[doc = r" Backend kind."]
    #[arg(long, value_enum, value_name = "KIND")]
    pub kind: OnchainKind,
    #[doc = r" Unique display label."]
    #[arg(long)]
    pub label: String,
    #[doc = r" Backend URL such as Electrum `tcp://127.0.0.1:50301`, Bitcoin Core"]
    #[doc = r" `http://127.0.0.1:18743`, or Esplora `http://127.0.0.1:3000`."]
    #[arg(long)]
    pub url: String,
    #[doc = r" Bitcoin Core cookie-file path, read when the source is used. Required for `bitcoin-rpc` only."]
    #[arg(long)]
    pub cookie: Option<String>,
    #[doc = r" Per-request timeout in seconds. Defaults to 10; accepts 1 through 60."]
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..=60))]
    pub timeout_seconds: Option<u64>,
    #[doc = "Pin the first TLS server certificate for this source without a prompt."]
    #[arg(long, conflicts_with = "ca_file")]
    pub trust: bool,
    #[doc = "PEM root CA file for this TLS source."]
    #[arg(long, value_name = "FILE")]
    pub ca_file: Option<std::path::PathBuf>,
}

#[doc = r" Backend choices of `onchain add --kind` and `setup --onchain-kind`."]
#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum OnchainKind {
    #[doc = r" Electrum server over TCP or TLS."]
    Electrum,
    #[doc = r" Bitcoin Core JSON-RPC endpoint."]
    BitcoinRpc,
    #[doc = r" Esplora HTTP API endpoint."]
    Esplora,
}

impl From<OnchainKind> for clams_engine::api::catalogue::OnchainSourceKind {
    fn from(kind: OnchainKind) -> Self {
        match kind {
            OnchainKind::Electrum => Self::Electrum,
            OnchainKind::BitcoinRpc => Self::BitcoinRpc,
            OnchainKind::Esplora => Self::Esplora,
        }
    }
}

#[doc = r" Chain choices of `onchain add --chain`."]
#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum Chain {
    #[doc = r" Bitcoin."]
    Bitcoin,
    #[doc = r" Liquid."]
    Liquid,
}

#[derive(Args)]
#[command(after_help = r#"Examples:
  clams onchain list
  clams onchain list --limit 50 --json

Continue to the next page (requires jq):
  cursor=$(clams onchain list --limit 1 --json | jq -r '.next // empty')
  [ -z "$cursor" ] || clams onchain list --limit 1 --cursor "$cursor" --json

Returns one page in UUID order. --limit accepts 1 through 1000 and defaults to 100. JSON uses schema clams.onchain-list.v1 with items and next; next=null means the last page. Pass the opaque next token to --cursor. A cursor belongs to its root and data revision; after a data change, restart without --cursor.

The table shows ID, chain, kind, revision and label. JSON items include chain, kind, label, timeout_seconds and revision. Use onchain get UUID_OR_LABEL for the saved URL and other settings. Requires an existing book; a missing book fails with exit 1 and is not created.

Results go to stdout; errors go to stderr. Exit 0 means the page was read, exit 1 means validation or storage failed, and exit 2 means invalid command arguments."#)]
pub(crate) struct ListArgs {
    #[doc = "Maximum sources per page, from 1 through 1000."]
    #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(u32).range(1..=1000), value_name = "N")]
    pub limit: u32,
    #[doc = "Opaque continuation token returned as next by a previous JSON page. Omit for the first page."]
    #[arg(long)]
    pub cursor: Option<String>,
}

#[derive(Args)]
#[command(after_help = r#"Examples:
  clams onchain get "Local Electrum"
  clams onchain get 00000000-0000-4000-8000-000000000021 --json

Reads one saved source without changing the root or contacting the backend. SOURCE is a UUID or case-sensitive exact label; ambiguous UUID/label matches are rejected. Quote labels containing spaces. Use onchain list to find available sources. An absent root, unknown source or deleted source fails.

JSON uses schema clams.onchain-get.v1 with id, label, chain, kind, url, timeout_seconds, revision and cookie_path. cookie_path is the saved Bitcoin Core cookie-file path, or null for other kinds. Cookie contents are never read or printed. With explicit TLS trust, tls_trust is custom-ca or pinned-certificate.

Results go to stdout; errors go to stderr. Exit 0 means the source was read, exit 1 means lookup or storage failed, and exit 2 means invalid command arguments."#)]
pub(crate) struct GetArgs {
    #[doc = "Saved source UUID or case-sensitive exact label. Ambiguous matches are rejected."]
    #[arg(value_name = "SOURCE")]
    pub source: String,
}

#[derive(Args)]
#[command(group(clap::ArgGroup::new("onchain_edits").required(true).multiple(true).args([
    "label", "url", "cookie", "timeout_seconds", "trust", "ca_file"
])))]
#[command(after_help = r#"Examples:
  clams onchain update "Local Electrum" --label "Home Electrum"
  clams onchain update "Local Core" --timeout-seconds 20 --dry-run --json
  clams onchain update 00000000-0000-4000-8000-000000000021 --url tcp://127.0.0.1:50302
  clams onchain update "Local Core" --cookie ./replacement.cookie

SOURCE is a UUID or case-sensitive exact label. Ambiguous UUID/label matches are rejected. Quote labels containing spaces; use the current label when renaming a source. Use onchain list to find sources and onchain get SOURCE to inspect saved settings.

Supply at least one of --label, --url, --cookie, --timeout-seconds, --trust or --ca-file. Omitted settings keep their saved values, including custom timeouts and Bitcoin Core cookie paths. The chain and backend kind stay fixed. To reset the timeout to its default, explicitly pass --timeout-seconds 10. An update that repeats every saved value writes nothing and keeps the source and root revisions.

Requires an existing root and a live source. Use --trust to explicitly accept a replacement server certificate, or --ca-file FILE to replace the selected TLS trust with a PEM root. Changing the URL clears saved TLS trust unless new trust is supplied. Only --trust contacts the backend. --dry-run validates the proposed settings and predicts source/root revisions without writing. It accepts --ca-file and rejects --trust. Another writer can change the root before a later apply.

JSON uses schema clams.onchain-update.v1 with source_id, kind, timeout_seconds, revision, root_revision and status=applied, or status=unchanged for a repeat; --dry-run returns status=dry_run, dry_run=true and would_change, false for a repeat. Results go to stdout; errors go to stderr. Exit 0 means the update or preview succeeded, exit 1 means lookup, validation or storage failed, and exit 2 means invalid command arguments."#)]
pub(crate) struct UpdateArgs {
    #[doc = "Existing source UUID or case-sensitive exact label. Ambiguous matches are rejected."]
    #[arg(value_name = "SOURCE")]
    pub source: String,
    #[doc = "New unique display label. Omit to keep the saved label."]
    #[arg(long)]
    pub label: Option<String>,
    #[doc = "New URL for the existing backend kind. Omit to keep the saved URL."]
    #[arg(long)]
    pub url: Option<String>,
    #[doc = "New Bitcoin Core cookie-file path. Omit to keep the saved path; rejected for other kinds."]
    #[arg(long)]
    pub cookie: Option<String>,
    #[doc = "New per-request timeout in seconds, from 1 through 60. Omit to keep the saved timeout."]
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..=60))]
    pub timeout_seconds: Option<u64>,
    #[doc = r" Check the change against the current root and print the result without writing."]
    #[arg(short = 'n', long)]
    pub dry_run: bool,
    #[doc = "Pin the first TLS server certificate for this source without a prompt."]
    #[arg(long, conflicts_with = "ca_file", conflicts_with = "dry_run")]
    pub trust: bool,
    #[doc = "PEM root CA file for this TLS source."]
    #[arg(long, value_name = "FILE")]
    pub ca_file: Option<std::path::PathBuf>,
}

#[derive(Args)]
#[command(after_help = removal::help(r#"Examples:
  clams onchain delete "Local Electrum" --dry-run --json
  clams onchain delete "Local Electrum" --yes
  clams onchain delete 00000000-0000-4000-8000-000000000021 --yes --json

SOURCE is a UUID or case-sensitive exact label. Ambiguous UUID/label matches are rejected. Quote labels containing spaces. Use onchain list to find sources and onchain get SOURCE to inspect saved settings.

Retires the saved backend without contacting it or reading its cookie file. The source disappears from list/get and its UUID cannot be registered again. Connections and archived accounting data remain. Connections configured with this source must be reconfigured to another source before they can sync.

Requires an existing root and a live source. --dry-run validates the deletion and predicts the root revision without writing; another writer can change the root before a later apply.

JSON uses schema clams.onchain-delete.v1 with source_id, root_revision and status=applied; --dry-run returns status=dry_run, dry_run=true and would_change=true. Results go to stdout; prompts and errors go to stderr. Exit 0 means the deletion or preview succeeded, exit 1 means lookup, confirmation or storage failed, and exit 2 means invalid command arguments."#))]
pub(crate) struct DeleteArgs {
    #[doc = "Existing source UUID or case-sensitive exact label. Ambiguous matches are rejected."]
    #[arg(value_name = "SOURCE")]
    pub source: String,
    #[command(flatten)]
    pub removal: removal::RemovalArgs,
}
