#![doc = "Explains custom CSV mapping fields with a matching statement and mapping."]

use super::{Field, Reference, choice, conditional, field, reference};
use serde_json::{Value, json};

pub(in crate::config) fn custom() -> Reference {
    let mut fields = vec![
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
            "Match the encoding of the timestamp column. RFC 3339 requires an explicit offset, such as Z.",
        ),
    ];
    fields.extend([
        field(
            "quote_asset",
            "object",
            false,
            "Explicit registered fiat quote asset. Required when an amount uses quote or quote_minor. Omit --usd-asset for mappings with quote_asset.",
        ),
        conditional(
            "quote_asset.code",
            "string",
            "quote_asset is present",
            "Exact catalogue currency code, for example NGN.",
        ),
        conditional(
            "quote_asset.precision",
            "integer",
            "quote_asset is present",
            "Decimal places in the export. A book with fewer decimal places accepts exactly representable quote amounts. quote_minor requires the exact catalogue precision.",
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
            "This mapping reads a deposit-only CSV with BTC amounts and a separate fee column. Column names match the CSV header exactly. Required nested fields apply within the selected event and selector variants. Use --preview to inspect mapped rows before writing. To print the bundled layouts or a node or chain example, use --input kraken, phoenix, river, lightning, onchain or liquid with --example.",
            fields,
            example(),
        )
    }
}

fn pattern_fields() -> Vec<Field> {
    vec![
        field(
            "patterns",
            "array of objects",
            true,
            "Supply 1 to 16 row patterns. Exactly one matching pattern interprets a row. Unmatched and ambiguous rows remain available for review.",
        ),
        field(
            "patterns[].name",
            "string",
            true,
            "A unique diagnostic name that identifies this rule in review evidence.",
        ),
        field(
            "patterns[].all_of",
            "array of predicates",
            true,
            "All predicates must match. A sole pattern can use [] to apply to all rows. Use at most four predicates, each on a different column.",
        ),
        field(
            "patterns[].all_of[].column",
            "string",
            true,
            "Exact case-sensitive CSV header for this predicate.",
        ),
        field(
            "patterns[].all_of[].equals",
            "string",
            true,
            "Exact decoded cell value to match, including case and whitespace.",
        ),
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
            "Use deposit or withdrawal for standalone fee-free fiat, or mining_payout or interest_payout for a fee-free BTC credit.",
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
            "kind is managed_deposit, managed_withdrawal, managed_trade or paired_trade_leg",
            "Total fee in a traded unit, or BTC for deposits and withdrawals. Deposits with a positive fee remain for review, as do rows with an empty fee cell. Use literal_zero only for a known zero fee.",
        ),
    ]
}

fn column_fields(fields: &mut Vec<Field>, path: &str) {
    fields.push(field(
        &format!("{path}.column"),
        "string",
        true,
        "Exact header name, including capitalization.",
    ));
    fields.push(choice(&format!("{path}.handling"), &["exact", "trim"], "Use exact to keep cell text as supplied or trim to remove surrounding whitespace before parsing."));
}

fn amount_fields(fields: &mut Vec<Field>, role: &str) {
    let path = format!("patterns[].event.{role}");
    let description = if role == "fee" {
        r#"Use {"column":{"column":"Fee","handling":"exact"}} to read the fee. For an explicitly known zero fee use "literal_zero" with unsigned sign."#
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
    fields.push(choice(&format!("{path}.unit"), &["btc", "sat", "msat", "usd", "usd_cent", "quote", "quote_minor"], "Choose the denomination in the CSV. BTC accepts up to 11 decimal places, sat 3 and USD 2. quote uses quote_asset.precision. msat, usd_cent and quote_minor use integers."));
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
