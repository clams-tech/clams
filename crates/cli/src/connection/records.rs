#![doc = "Presents local source-record IDs and retained bytes without accounting interpretation."]

use super::selector;
use crate::{
    args::connection::records::{RecordsArgs, RecordsCommand},
    storage::{CliResult, Output, output, record_output},
    table,
};
use bitcoin::hex::DisplayHex as _;
use clams_engine::connections::ConnectionSourceRecord;
use clams_source::RecordEncoding;
use serde_json::json;

#[doc = "The versioned JSON schema name of a `connection records get` result."]
const GET_SCHEMA: &str = "clams.connection-records-get.v1";

pub(super) fn run(args: &RecordsArgs) -> CliResult<Output> {
    let selection = match &args.command {
        RecordsCommand::List(args) => &args.selection,
        RecordsCommand::Get(args) => &args.selection,
    };
    let engine = crate::book::open()?;
    let connection = selector::resolve_connection(&engine, &selection.connection)?;
    match &args.command {
        RecordsCommand::List(args) => {
            let limit = usize::try_from(crate::storage::page_limit(args.limit)?.rows())?;
            let cursor: Option<String> =
                crate::presentation::decode_optional_cursor(args.cursor.as_deref(), "record")?;
            let page = engine.connection_records_page(
                connection,
                selection.kind.into(),
                cursor.as_deref(),
                limit,
            )?;
            let rows = page
                .items
                .iter()
                .map(|id| vec![id.clone()])
                .collect::<Vec<_>>();
            let mut message = table::listing(
                &["Record"],
                &rows,
                "No records are retained in this collection.",
            );
            let next = crate::presentation::encode_optional_cursor(page.next.as_ref())?;
            if let Some(cursor) = next.as_deref() {
                crate::presentation::push_continuation(&mut message, cursor);
            }
            output(
                message,
                json!({"schema": "clams.connection-records-list.v1", "items": page.items, "next": next}),
            )
        }
        RecordsCommand::Get(args) => {
            let record = engine.connection_source_record(connection, selection.kind.into(), &args.record)?
                .ok_or("record is not retained by this connection in the selected collection; run connection records list")?;
            let (encoding, bytes) = match record {
                ConnectionSourceRecord::Bytes { encoding, bytes } => (encoding, bytes),
                ConnectionSourceRecord::WalletOutput(row) => {
                    return record_output(
                        table::render(
                            &["Output", "Owned", "Height"],
                            &[vec![
                                args.record.clone(),
                                row.owned.to_string(),
                                row.height.to_string(),
                            ]],
                        ),
                        json!({"schema": GET_SCHEMA, "id": args.record, "output": {"txid": row.txid.to_string(), "vout": row.vout, "owned": row.owned, "height": row.height}}),
                    );
                }
                _ => return Err("unsupported source record type".into()),
            };
            let hex = bytes.as_hex().to_string();
            let body = if crate::presentation::json_mode() {
                String::new()
            } else if encoding == RecordEncoding::Json {
                std::str::from_utf8(&bytes)?.to_owned()
            } else {
                hex.clone()
            };
            record_output(
                format!("Record {} ({})\n{body}", args.record, encoding.as_str()),
                json!({"schema": GET_SCHEMA, "id": args.record, "encoding": encoding, "bytes": hex}),
            )
        }
    }
}
