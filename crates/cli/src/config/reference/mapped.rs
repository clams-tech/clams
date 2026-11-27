#![doc = "Editable examples of column layouts accepted by mapped imports."]

use super::{Field, Reference, custom, field, reference};
use crate::storage::CliResult;
use clams_source::csv_mapping::{CsvLayout, CsvMapping};
use serde_json::{Value, json};

pub(in crate::config) fn mapping(input: Option<&str>) -> CliResult<Reference> {
    let Some(format) = input else {
        return Ok(custom());
    };
    if let Some(guide) = bundled_exchange(format)? {
        return Ok(guide);
    }
    let (mapping, description, csv) = mapped_format_spec(format)?;
    let mut example = serde_json::to_value(mapping)?;
    if let Value::Object(fields) = &mut example {
        fields.insert("format".into(), json!(format));
    }
    let mut fields = vec![
        field(
            "version",
            "string",
            false,
            "Mapping schema version as MAJOR.MINOR, defaulting to 1.0. Current release supports 1.0.",
        ),
        field(
            "format",
            "string",
            true,
            "Select the accounting facts supplied by the file.",
        ),
    ];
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

fn mapped_format_spec(format: &str) -> CliResult<(CsvMapping, &'static str, Option<&'static str>)> {
    match format {
        "phoenix" => Ok((
            clams_source::phoenix::payment_history_mapping(),
            "Phoenix and Phoenixd wallet-payment field semantics. Keep the wallet UUID, payment hash, signed millisatoshi amount, mining fee, service fee and fee credit distinct.",
            None,
        )),
        "river" => Ok((
            clams_source::river::account_activity_mapping(),
            "River Account Activity and realized-sales layouts. Account Activity identifies provider events by Reference Code.",
            None,
        )),
        "onchain" => Ok((
            identity_mapping(
                &["txid"],
                &[
                    "raw_transaction",
                    "block_hash",
                    "block_height",
                    "block_time",
                    "prevouts",
                ],
            ),
            "Select an Address, Xpub or Descriptor connection for the owning Bitcoin wallet. Map the transaction ID and available consensus bytes, block hash, height and Unix block time. prevouts is an optional JSON array of txid, vout, sats and hex script_pubkey. For missing facts, --hydrate fetches them from the wallet's configured onchain source.",
            Some("txid\n0000000000000000000000000000000000000000000000000000000000000001\n"),
        )),
        "liquid" => Ok((
            identity_mapping(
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
            ),
            "Use a configured Liquid descriptor wallet. Supply the Elements transaction ID and available consensus hex and block coordinates. outputs and prevouts can carry resolved asset_id, value in atoms, vout and hex script_pubkey. Include the previous txid on prevouts. parent_transactions is an array of consensus hex. For a txid without block coordinates, use a saved Liquid Esplora source or sync the wallet and import again.",
            Some("txid\n0000000000000000000000000000000000000000000000000000000000000001\n"),
        )),
        "lightning" => {
            let clams_source::csv_mapping::StatementMapping::Lightning(mapping) =
                clams_source::csv_mapping::decode_statement_mapping(bundled("node-invoices")?)?
            else {
                return Err("node invoice example must declare the lightning format".into());
            };
            Ok((
                mapping,
                "Select the exported records with json_records, then map each field by key or JSON Pointer. Each file replaces all mapped Lightning records for the selected connection, including other record kinds. This example imports settled invoices. For a CSV export, omit json_records and use its column headers.",
                None,
            ))
        }
        _ => Err(
            "unknown mapping format; choose exchange, gemini, kraken, phoenix, river, lightning, onchain or liquid"
                .into(),
        ),
    }
}

fn identity_mapping(required: &[&str], optional: &[&str]) -> CsvMapping {
    CsvMapping {
        version: clams_source::csv_mapping::MappingVersion::default(),
        layouts: vec![CsvLayout::identity(required, optional)],
    }
}

fn bundled_exchange(format: &str) -> CliResult<Option<Reference>> {
    match format {
        "exchange" => Ok(Some(custom())),
        "gemini" => {
            let mut guide = custom();
            guide.description = "Gemini transaction history CSV with split Date and Time (UTC) columns, bracketed debits, BTC/USD and BTC/DAI trades, ETHBTC sells as BTC deposits with BTC fees, and ignored non-BTC rows. Register DAI as a stablecoin with fixed-quote valuation to USD before importing.".into();
            guide.example_configuration = serde_json::from_slice(bundled("gemini")?)?;
            guide.example_csv = Some(
                "Date,Time (UTC),Type,Symbol,USD Amount USD,Fee (USD) USD,BTC Amount BTC,Fee (BTC) BTC,DAI Amount DAI,Fee (DAI) DAI,Trade ID,TxHash\n2026-09-01,12:00:00.100,Buy,BTCUSD,\"($600.00)\",\"($2.00)\",0.01000000 BTC,,,,trade-1,\n",
            );
            Ok(Some(guide))
        }
        "kraken" => {
            let mut guide = custom();
            guide.description = "BTC/USD spot trades in Kraken ledger exports. Each fill must contain a matching debit and credit with the same refid and time. The fee stays in the asset charged on that leg. Other assets or ledger operations remain in review.".into();
            guide.example_configuration = serde_json::from_slice(bundled("kraken")?)?;
            guide.example_csv = Some(
                "refid,time,type,asset,amount,fee\nfill-7,2025-08-02 15:26:01,trade,ZUSD,-100.0000,0.2500\nfill-7,2025-08-02 15:26:01,trade,XXBT,0.001,0\n",
            );
            Ok(Some(guide))
        }
        _ => Ok(None),
    }
}

pub(super) fn layout_fields(required: bool) -> Vec<Field> {
    let mut fields = vec![
        field(
            "layouts",
            "array",
            required,
            "Declare alternatives for different exports. Exactly one layout must match the header. In a custom mapping, source_id, timestamp and pattern selectors then name layout columns, and every layout must define each column they use.",
        ),
        field(
            "layouts[].columns",
            "object",
            true,
            "Map each canonical field name to a source column, a literal, or a composite, join or first_non_empty of several columns.",
        ),
        field(
            "layouts[].columns.*.column",
            "string",
            false,
            "Exact case-sensitive source header (or JSON key or Pointer) to read.",
        ),
        field(
            "layouts[].columns.*.optional",
            "boolean",
            false,
            "Set true when the header may be absent from the file. The default is false.",
        ),
        Field {
            choices: &["exact", "trim"],
            ..field(
                "layouts[].columns.*.handling",
                "string",
                false,
                "Use trim to remove surrounding whitespace before values and transform. The default is exact.",
            )
        },
        field(
            "layouts[].columns.*.values",
            "object",
            false,
            "Replace exact cell values after handling, such as {\"Sell\": \"sell\"}. Unlisted values pass through.",
        ),
        field(
            "layouts[].columns.*.literal",
            "string",
            false,
            "Use this constant for every row instead of reading a column.",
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
            "layouts[].columns.*.join",
            "array of column names",
            false,
            "Join two or more headers with separator (default empty), applying handling to each cell and transform to the joined text. Any empty component yields empty text, such as joining Date and Time with separator \" \" for utc_date_time.",
        ),
        field(
            "layouts[].columns.*.first_non_empty",
            "array of column names",
            false,
            "Select the first nonempty cell from two or more headers in order, then apply optional values and transform.",
        ),
        field(
            "layouts[].columns.*.transform",
            "string or object",
            false,
            "Convert a selected value using utc_date_time (YYYY-MM-DD HH:MM:SS with optional fraction), unix_seconds, unix_milliseconds, a {\"format\": \"%m/%d/%Y, %I:%M:%S %p\"} strftime object without an offset, or a decimal object. The default is identity. Timestamp transforms read the time as UTC and output RFC 3339, so set timestamp.encoding to rfc3339 when the timestamp selector uses a transformed column.",
        ),
    ];
    fields.extend(decimal_fields());
    fields.push(field(
        "layouts[].dialect",
        "object",
        false,
        "Set delimiter to comma, semicolon or tab, quote to double, single or none, and skip_rows (0 to 64) to skip leading non-header lines. All layouts use the same dialect.",
    ));
    fields
}

fn decimal_fields() -> Vec<Field> {
    vec![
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

fn bundled(id: &str) -> CliResult<&'static [u8]> {
    Ok(crate::connection::custom::template::bundled(id)
        .ok_or_else(|| format!("bundled template {id} is missing"))?)
}
