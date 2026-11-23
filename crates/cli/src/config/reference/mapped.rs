#![doc = "Editable examples of column layouts accepted by mapped imports."]

use super::{Field, Reference, custom, field, reference};
use crate::storage::CliResult;
use clams_source::csv_mapping::{CsvLayout, CsvMapping};
use serde_json::{Value, json};

pub(in crate::config) fn mapping(input: Option<&str>) -> CliResult<Reference> {
    let Some(format) = input else {
        return Ok(custom());
    };
    let (mapping, description, csv) = match format {
        "exchange" => return Ok(custom()),
        "kraken" => {
            let mut guide = custom();
            guide.description = "BTC/USD spot trades in Kraken ledger exports. Each fill must contain a matching debit and credit with the same refid and time. The fee stays in the asset charged on that leg. Other assets or ledger operations remain in review.".into();
            guide.example_configuration =
                serde_json::from_slice(include_bytes!("../mappings/kraken-btc-usd-ledger.json"))?;
            guide.example_csv = Some(
                "refid,time,type,asset,amount,fee\nfill-7,2025-08-02 15:26:01,trade,ZUSD,-100.0000,0.2500\nfill-7,2025-08-02 15:26:01,trade,XXBT,0.001,0\n",
            );
            return Ok(guide);
        }
        "phoenix" => (
            clams_source::phoenix::payment_history_mapping(),
            "Phoenix and Phoenixd wallet-payment field semantics. Keep the wallet UUID, payment hash, signed millisatoshi amount, mining fee, service fee and fee credit distinct.",
            None,
        ),
        "river" => (
            clams_source::river::account_activity_mapping(),
            "River Account Activity and realized-sales layouts. Account Activity identifies provider events by Reference Code.",
            None,
        ),
        "onchain" => (
            CsvMapping {
                layouts: vec![CsvLayout::identity(
                    &["txid"],
                    &[
                        "raw_transaction",
                        "block_hash",
                        "block_height",
                        "block_time",
                        "prevouts",
                    ],
                )],
            },
            "Select an Address, Xpub or Descriptor connection for the owning Bitcoin wallet. Map the transaction ID and available consensus bytes, block hash, height and Unix block time. prevouts is an optional JSON array of txid, vout, sats and hex script_pubkey. For missing facts, --hydrate SOURCE selects a saved Bitcoin provider.",
            Some("txid\n0000000000000000000000000000000000000000000000000000000000000001\n"),
        ),
        "liquid" => (
            CsvMapping {
                layouts: vec![CsvLayout::identity(
                    &["txid"],
                    &[
                        "raw_transaction",
                        "block_hash",
                        "block_height",
                        "block_time",
                        "outputs",
                        "prevouts",
                        "parent_transactions",
                    ],
                )],
            },
            "Use a configured Liquid descriptor wallet. Supply the Elements transaction ID and available consensus hex and block coordinates. outputs and prevouts can carry resolved asset_id, value in atoms, vout and hex script_pubkey. Include the previous txid on prevouts. parent_transactions is an array of consensus hex. For a txid without block coordinates, use a saved Liquid Esplora source or sync the wallet and import again.",
            Some("txid\n0000000000000000000000000000000000000000000000000000000000000001\n"),
        ),
        "lightning" => (
            {
                let clams_source::csv_mapping::StatementMapping::Lightning(mapping) =
                    clams_source::csv_mapping::decode_statement_mapping(include_bytes!(
                        "../mappings/node-invoices.json"
                    ))?
                else {
                    return Err("node invoice example must declare the lightning format".into());
                };
                mapping
            },
            "Select the exported records with json_records, then map each field by key or JSON Pointer. Each file replaces all mapped Lightning records for the selected connection, including other record kinds. This example imports settled invoices. For a CSV export, omit json_records and use its column headers.",
            None,
        ),
        _ => {
            return Err(
                "unknown mapping format; choose exchange, kraken, phoenix, river, lightning, onchain or liquid"
                    .into(),
            );
        }
    };
    let mut example = serde_json::to_value(mapping)?;
    if let Value::Object(fields) = &mut example {
        fields.insert("format".into(), json!(format));
    }
    let mut fields = vec![field(
        "format",
        "string",
        true,
        "Select the accounting facts supplied by the file.",
    )];
    fields.extend(layout_fields(true));
    if format == "lightning" {
        fields.extend(lightning_fields());
    }
    Ok(Reference {
        example_json_input: (format == "lightning").then(|| json!({"records":[{"hash":"0000000000000000000000000000000000000000000000000000000000000001","status":"paid","received":{"msat":25001,"time_ms":1_735_689_600_123_i64}}]})),
        example_csv: csv,
        ..reference(description, fields, example)
    })
}

pub(super) fn layout_fields(required: bool) -> Vec<Field> {
    vec![
        field(
            "layouts",
            "array",
            required,
            "Declare alternatives for different exports. Exactly one layout must match the header.",
        ),
        field(
            "layouts[].columns",
            "object",
            true,
            "Map each canonical field to a column by name or to an explicit literal. A column can be optional, trim whitespace and substitute exact input values through values.",
        ),
        field(
            "layouts[].json_records",
            "JSON Pointer",
            false,
            "Read a JSON export. Use an empty string for a top-level record or array, or a path such as /result/items for a nested array. Column selectors are keys or JSON Pointers relative to each record.",
        ),
        field(
            "layouts[].requires",
            "array",
            false,
            "Additional headers that identify this layout.",
        ),
        field(
            "layouts[].excludes",
            "array",
            false,
            "Headers that rule out this layout.",
        ),
        field(
            "layouts[].columns.*.composite",
            "array of column names",
            false,
            "Use two or more headers in a fixed order to compose a stable identity. Every component must be present.",
        ),
        field(
            "layouts[].columns.*.transform",
            "string or object",
            false,
            "Convert a selected value using utc_date_time, english_month_12_hour, unix_seconds, unix_milliseconds or a decimal object. The default is identity.",
        ),
        field(
            "layouts[].columns.*.transform.decimal",
            "object",
            false,
            "Read a number as the export spells it and convert it to plain decimal text such as -1234.56.",
        ),
        field(
            "layouts[].columns.*.transform.decimal.prefix",
            "string",
            false,
            "Exact text required before the digits, such as $. The default is none.",
        ),
        field(
            "layouts[].columns.*.transform.decimal.group_separator",
            "character",
            false,
            "Thousands separator, such as a comma. Groups after the first must have exactly three digits. The default is none.",
        ),
        field(
            "layouts[].columns.*.transform.decimal.suffix",
            "string",
            false,
            "Exact text required after the digits, such as \" BTC\". The default is none.",
        ),
        field(
            "layouts[].columns.*.transform.decimal.decimal_separator",
            "character",
            false,
            "Separator between whole and fractional digits, such as a comma in 1.234,56. The default is a period.",
        ),
        field(
            "layouts[].columns.*.transform.decimal.minus_sign",
            "character",
            false,
            "Character every minus notation uses, such as the Unicode minus sign. The default is a hyphen.",
        ),
        field(
            "layouts[].columns.*.transform.decimal.positive",
            "array",
            false,
            "Accepted positive spellings: unmarked as in 12.20, plus as in +$12.20 and plus_after_prefix as in $+12.20. The default is [\"unmarked\"]; a declared list replaces it.",
        ),
        field(
            "layouts[].columns.*.transform.decimal.negative",
            "array",
            false,
            "Accepted negative spellings: minus as in -$12.20, minus_after_prefix as in $-12.20, trailing_minus as in 12.20- after any suffix, and brackets as in ($12.20) around the whole cell. The default is [\"minus\"]; a declared list replaces it, so list minus too to keep accepting -12.20.",
        ),
        field(
            "layouts[].dialect",
            "object",
            false,
            "Set delimiter to comma, semicolon or tab. Set quote to double, single or none. All layouts use the same dialect.",
        ),
    ]
}

fn lightning_fields() -> Vec<Field> {
    vec![
        field(
            "layouts[].columns.kind",
            "selector",
            true,
            "Map invoice, payment, payment_part, forward, channel, chain_movement or channel_movement. Use a literal for a single-kind file.",
        ),
        field(
            "layouts[].columns.id",
            "selector",
            true,
            "Stable record ID within the owning node and kind. For a channel, use the channel ID.",
        ),
        field(
            "layouts[].columns.status",
            "selector",
            false,
            "Settlement rows use settled, pending or failed. Channels use open or closed.",
        ),
        field(
            "invoice",
            "canonical fields",
            false,
            "Map payment_hash and the received amount_msat and settled_at for a settled invoice. Optional fields include requested_msat, created_at and description. Times accept Unix seconds or RFC 3339.",
        ),
        field(
            "payment",
            "canonical fields",
            false,
            "Map payment_hash, created_at and, for completed payments, settled_at, amount_msat and fee_msat. The amount excludes the fee.",
        ),
        field(
            "payment_part",
            "canonical fields",
            false,
            "Map payment_hash, created_index, group_id, part_id, created_at, sent_msat, and settled_at for a settled part. amount_msat is the optional principal.",
        ),
        field(
            "forward",
            "canonical fields",
            false,
            "Map incoming_channel, outgoing_channel, incoming_msat, outgoing_msat and settled_at for settled forwards. A stated fee_msat must equal incoming_msat minus outgoing_msat. Optional fields include created_at, incoming_htlc_id and outgoing_htlc_id.",
        ),
        field(
            "channel",
            "canonical fields",
            false,
            "Map funding_txid and funding_vout. Optional fields include capacity_sat, opened_height, closing_txid and closed_height. The anchor alone does not establish contributions or closing allocations.",
        ),
        field(
            "chain_movement, channel_movement",
            "canonical fields",
            false,
            "Map created_index, timestamp (Unix seconds), account_id, primary_tag, credit_msat and debit_msat. Chain evidence can also identify the utxo and spending_txid.",
        ),
    ]
}
