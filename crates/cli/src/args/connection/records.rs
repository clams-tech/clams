#![doc = "Arguments for offline source-record pages and exact reads."]

use super::{Args, Subcommand};
use clams_engine::connections::ConnectionRecordKind;

#[derive(Args)]
pub(crate) struct RecordsArgs {
    #[command(subcommand)]
    pub command: RecordsCommand,
}

#[derive(Subcommand)]
pub(crate) enum RecordsCommand {
    #[doc = "List one page of retained source record IDs."]
    List(RecordListArgs),
    #[doc = "Read a retained source record by the ID printed by list."]
    Get(RecordGetArgs),
}

#[derive(Args)]
pub(crate) struct RecordSelection {
    #[doc = "Registered active connection UUID or case-sensitive exact label."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub connection: String,
    #[doc = "Collection: invoices, payments, forwards, channels, wallet-outputs or transactions."]
    #[arg(long, value_name = "KIND")]
    pub kind: ConnectionRecordKind,
}

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams-cli connection records list --connection 'My wallet' --kind transactions --json\n  clams-cli connection records list --connection UUID --kind invoices --limit 50 --cursor '<next>' --json\n\nCore Lightning and LND retain invoices, payments, forwards, channels, wallet-outputs and confirmed transactions. NWC retains transactions; Phoenixd retains payments; Address, xpub, descriptor and Liquid descriptor connections retain confirmed transactions. Import-only connections have no native record collection. Reads are local and do not require published journals.\n\nJSON uses schema clams.connection-records-list.v1 with items as record ID strings and next as the exclusive cursor. Copy next into --cursor; null means done. A full final page may be followed by an empty page. Node, NWC and Phoenixd provider IDs are hexadecimal; Bitcoin and Liquid transaction IDs use their usual spelling; LND wallet output IDs are txid:vout. Results go to stdout and failures to stderr. Exit 0 includes an empty collection, 1 means lookup, collection, cursor or storage failure, and 2 means invalid arguments."
)]
pub(crate) struct RecordListArgs {
    #[command(flatten)]
    pub selection: RecordSelection,
    #[doc = "Maximum record IDs returned in this page, from 1 through 1000."]
    #[arg(long, default_value_t = 100)]
    pub limit: u32,
    #[doc = "Exclusive continuation printed as next by the preceding JSON page."]
    #[arg(long)]
    pub cursor: Option<String>,
}

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams-cli connection records get --connection UUID --kind invoices --record '<ID from list>'\n  clams-cli connection records get --connection 'My wallet' --kind transactions --record TXID --json\n\nReads one record from the selected local connection and collection. JSON uses schema clams.connection-records-get.v1 with id, encoding and bytes, with bytes encoded as lowercase hexadecimal. Human output prints native JSON text or binary hexadecimal. LND wallet outputs are shown as the retained txid, vout, owned and height facts. Malformed source text remains available as hexadecimal. Nothing is decoded into accounting or fetched from the provider. Results go to stdout; errors go to stderr. Exit 0 means found, 1 means unavailable record, invalid ID, unsupported collection or storage failure, and 2 means invalid arguments."
)]
pub(crate) struct RecordGetArgs {
    #[command(flatten)]
    pub selection: RecordSelection,
    #[doc = "Exact record ID printed by connection records list."]
    #[arg(long, value_name = "ID")]
    pub record: String,
}
