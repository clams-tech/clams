#![doc = "Explains custom CSV mapping fields with a matching statement and mapping."]

use super::{Field, Reference, choice, conditional, field, reference};
use serde_json::{Value, json};

pub(in crate::config) fn custom() -> Reference {
    let mut fields = vec![
        field(
            "version",
            "string",
            false,
            "Mapping schema version as MAJOR.MINOR, defaulting to 1.0. Current release supports 1.0.",
        ),
        field(
            "stream_id",
            "string",
            true,
            "Stable identifier for this import stream. Use 1 to 64 ASCII letters, digits, underscores, hyphens or dots. Keep it consistent across later imports of this stream.",
        ),
        field(
            "source_id",
            "column selector",
            true,
            "Select the column containing the provider's unique event ID. Clams combines this ID with stream_id to identify the event.",
        ),
        field(
            "timestamp",
            "object",
            true,
            "Map the settlement time used to date each row.",
        ),
        field(
            "timestamp.selector",
            "column selector",
            true,
            "Select the column holding each row's settlement timestamp.",
        ),
        choice(
            "timestamp.encoding",
            &[
                "rfc3339",
                "unix_seconds",
                "unix_milliseconds",
                "utc_date_time",
            ],
            "Match the text of the selected column. rfc3339 requires an explicit offset, such as 2025-01-01T00:00:00Z. utc_date_time reads YYYY-MM-DD HH:MM:SS with an optional fraction as UTC. unix_seconds and unix_milliseconds read signed integers. A selected layout column with a timestamp transform requires rfc3339, because the transform outputs RFC 3339; other encodings reject the mapping.",
        ),
    ];
    fields.extend([
        field(
            "quote_asset",
            "object",
            false,
            "Single registered fiat or stablecoin quote asset. Required when an amount uses quote or quote_minor without quote_assets. Omit --usd-asset for mappings with quote_asset.",
        ),
        conditional(
            "quote_asset.code",
            "string",
            "quote_asset is present",
            "Exact catalogue asset code, for example USD, NGN or DAI.",
        ),
        conditional(
            "quote_asset.precision",
            "integer",
            "quote_asset is present",
            "Decimal places in the export. Decimal quote units accept any compatible catalogue precision when amounts fit; quote_minor requires the exact catalogue precision.",
        ),
        field(
            "quote_assets",
            "array of objects",
            false,
            "Multiple registered fiat or stablecoin quote assets (up to 16). Use instead of quote_asset when one CSV contains multiple quote currencies such as USD and DAI; name each quote amount's code in its asset field.",
        ),
    ]);
    fields.extend(super::mapped::layout_fields(false));
    fields.extend(pattern_fields());
    column_fields(&mut fields, "source_id");
    column_fields(&mut fields, "timestamp.selector");
    for role in [
        "gross_principal",
        "principal_excluding_fee",
        "amount",
        "gross_sold",
        "gross_bought",
        "fee",
    ] {
        amount_fields(&mut fields, role);
    }
    Reference {
        example_csv: Some("Id,Timestamp,Amount,Fee\npayment-1,2025-01-01T00:00:00Z,0.010,0\n"),
        ..reference(
            "This mapping reads a deposit-only CSV with BTC amounts and a separate fee column. Column names match the CSV header exactly. Required nested fields apply within the selected event and selector variants. Use --preview to inspect mapped rows before writing. To print the bundled layouts or a node or chain example, use --input gemini, kraken, phoenix, river, lightning, onchain or liquid with --example.",
            fields,
            example(),
        )
    }
}

fn pattern_fields() -> Vec<Field> {
    let mut fields = vec![
        field(
            "patterns",
            "array of objects",
            true,
            "Supply 1 to 64 row patterns. Exactly one matching pattern interprets a row. Unmatched and ambiguous rows remain available for review.",
        ),
        field(
            "patterns[].name",
            "string",
            true,
            "A unique diagnostic name that identifies this rule in review evidence.",
        ),
    ];
    fields.extend(predicate_fields());
    fields.extend([
        field(
            "patterns[].event",
            "object",
            true,
            "Choose the transaction kind and identify the columns for its amounts.",
        ),
        choice(
            "patterns[].event.kind",
            &[
                "managed_deposit",
                "managed_withdrawal",
                "managed_trade",
                "managed_movement",
                "paired_trade_leg",
                "ignore",
            ],
            "For two-row trades, use paired_trade_leg with a signed amount and its same-asset fee. Map source_id to the shared fill reference. A complete pair has one debit, one credit and at most one nonzero fee. ignore skips a matched non-economic row.",
        ),
        conditional(
            "patterns[].event.movement",
            "string",
            "kind is managed_movement",
            "Use deposit or withdrawal for standalone fiat, or mining_payout or interest_payout for a fee-free BTC credit. Add fee to a fiat movement when the source charges it from the managed balance; amount is then gross for a deposit and fee-exclusive for a withdrawal.",
        ),
        conditional(
            "patterns[].event.amount",
            "amount",
            "kind is managed_movement or paired_trade_leg",
            "Exact principal in the configured quote currency for a fiat movement or in BTC for a payout. Use the signed representation only for paired trade legs.",
        ),
        conditional(
            "patterns[].event.gross_principal",
            "amount",
            "kind is managed_deposit",
            "Positive BTC receipt before fees.",
        ),
        conditional(
            "patterns[].event.principal_excluding_fee",
            "amount",
            "kind is managed_withdrawal",
            "Positive BTC sent, excluding the fee.",
        ),
        conditional(
            "patterns[].event.gross_sold",
            "amount",
            "kind is managed_trade",
            "Positive gross amount sold. Supply --usd-asset for mappings using usd or usd_cent.",
        ),
        conditional(
            "patterns[].event.gross_bought",
            "amount",
            "kind is managed_trade",
            "Positive gross amount bought. One trade leg uses a BTC unit and the other uses the quote currency.",
        ),
        conditional(
            "patterns[].event.fee",
            "amount",
            "kind is managed_deposit, managed_withdrawal, managed_trade or paired_trade_leg; optional for a fiat managed_movement",
            "Total fee in BTC or a declared quote asset, or BTC for deposits and withdrawals. A managed_movement fee uses the movement amount's unit and asset. Deposits with a positive fee below gross principal record the gross receipt and explicit BTC fee (net custody is gross minus fee). Use column_or_zero when blank cells represent zero fees, or literal_zero for a known zero fee.",
        ),
        conditional(
            "patterns[].event.txid",
            "column selector",
            "optional when kind is managed_deposit or managed_withdrawal",
            "Optional Bitcoin transaction ID column (64 hex characters; empty cells are ignored). When present and unambiguous, Clams links the transfer to the matching on-chain Bitcoin transaction automatically.",
        ),
    ]);
    fields
}

fn predicate_fields() -> Vec<Field> {
    vec![
        field(
            "patterns[].all_of",
            "array of predicates",
            true,
            "All predicates must match. A sole pattern can use [] to apply to all rows. Use at most eight predicates, each on a different column.",
        ),
        field(
            "patterns[].all_of[].column",
            "string",
            true,
            "Exact case-sensitive CSV header, or layout column name when layouts are declared.",
        ),
        field(
            "patterns[].all_of[].equals",
            "string",
            false,
            "Exact decoded cell value to match, including case and whitespace. Declare exactly one condition per predicate: equals, not_equals, one_of, not_one_of or non_empty.",
        ),
        field(
            "patterns[].all_of[].not_equals",
            "string",
            false,
            "Exact decoded cell value that must not match.",
        ),
        field(
            "patterns[].all_of[].one_of",
            "array of strings",
            false,
            "Match when the cell equals any listed exact value (1 to 64 values).",
        ),
        field(
            "patterns[].all_of[].not_one_of",
            "array of strings",
            false,
            "Match when the cell differs from every listed exact value (1 to 64 values).",
        ),
        field(
            "patterns[].all_of[].non_empty",
            "boolean",
            false,
            "Set true to require a nonempty cell or false to require an empty cell.",
        ),
    ]
}

fn column_fields(fields: &mut Vec<Field>, path: &str) {
    fields.push(field(
        &format!("{path}.column"),
        "string",
        true,
        "Exact case-sensitive CSV header, or layout column name when layouts are declared.",
    ));
    fields.push(choice(&format!("{path}.handling"), &["exact", "trim"], "Use exact to keep cell text as supplied or trim to remove surrounding whitespace before parsing."));
}

fn amount_fields(fields: &mut Vec<Field>, role: &str) {
    let path = format!("patterns[].event.{role}");
    let description = if role == "fee" {
        r#"Use {"column":{"column":"Fee","handling":"exact"}} to read the fee, {"column_or_zero":{"column":"Fee","handling":"exact"}} when blank cells mean zero fee, or "literal_zero" with unsigned sign for a known zero fee."#
    } else {
        r#"Use {"column":{"column":"Amount","handling":"exact"}} with the CSV header containing this amount."#
    };
    fields.push(field(
        &format!("{path}.selector"),
        "amount selector",
        true,
        description,
    ));
    column_fields(fields, &format!("{path}.selector.column"));
    fields.push(choice(&format!("{path}.sign"), &["unsigned", "negative", "signed"], "Match the text in the cell. unsigned accepts digits without a sign prefix. negative requires a leading minus and rejects negative zero. signed is for the amount of a paired trade leg."));
    fields.push(choice(&format!("{path}.unit"), &["btc", "sat", "msat", "usd", "usd_cent", "quote", "quote_minor"], "Choose the denomination in the CSV. BTC accepts up to 11 decimal places, sat 3 and USD 2. quote uses the declared quote asset precision. msat, usd_cent and quote_minor use integers."));
    fields.push(field(
        &format!("{path}.asset"),
        "string",
        false,
        "Quote asset code from quote_assets (required when quote_assets is declared, optional when quote_asset is declared).",
    ));
    fields.push(Field {
        choices: &["half_away_from_zero"],
        ..field(
            &format!("{path}.rounding"),
            "string",
            false,
            "For unit quote only. Rounds decimal text with more places than the quote asset's catalogue precision, with midpoints away from zero. Omit to send over-precise rows to review.",
        )
    });
}

fn example() -> Value {
    let column = |name| json!({"column":name, "handling":"exact"});
    let amount =
        |name| json!({"selector":{"column":column(name)}, "sign":"unsigned", "unit":"btc"});
    json!({
        "stream_id":"wallet",
        "source_id":column("Id"),
        "timestamp":{"selector":column("Timestamp"),"encoding":"rfc3339"},
        "patterns":[{"name":"deposit","all_of":[],"event":{
            "kind":"managed_deposit","gross_principal":amount("Amount"),"fee":amount("Fee")
        }}]
    })
}
