# Create a custom import mapping

A mapping is a JSON file that tells Clams how to read a wallet, exchange or node export without writing code. Start with a small sample that includes a row of each kind you want to import. Identify the source's stable record IDs, what each amount measures, its unit and when the event settled. You can try the examples below in a book initialized with `clams-cli setup`.

## Authoring workflow (for humans and agents)

Follow this loop when creating a mapping for a new exchange or wallet export:

1. **Read the live schema from the CLI.** Run `clams-cli config connection import --json` for the complete field reference, and print a close starting point with `--input <format> --example`.
2. **Inspect the raw export before writing JSON.** Check:
   - Leading title/metadata lines before the header row (`dialect.skip_rows`).
   - Delimiter and quoting (`dialect.delimiter`, `dialect.quote`).
   - Exact, case-sensitive header names and distinct values in type/symbol/status columns.
   - How timestamps are formatted or split across columns (`join` + `timestamp.encoding`).
   - How amounts and signs are spelled: currency prefixes (`$`), unit suffixes (` BTC`), thousands separators (`,`), bracketed negatives (`($12.50)`), or blank cells for zero fees (`column_or_zero`).
   - Whether each amount is gross or net of fees, and whether summary/footer or non-BTC rows should be skipped (`ignore`).
3. **Set `"version": "1.0"`** (the default schema version). Clams validates `version` before parsing fields so unsupported future versions fail with a clear upgrade error instead of syntax errors.
4. **Register any stablecoin quote assets** in the book before saving the mapping (see [Quote currencies and stablecoins](#quote-currencies-and-stablecoins)). Saving a mapping registers the fiat currencies it quotes.
5. **Iterate with `--preview --mapping FILE --json` until clean.** Preview validates the draft mapping and returns every decoded row's outcome without writing to the book or saving the mapping. Keep adjusting `layouts` and `patterns` until `review_rows` is `0` (or only intentionally flagged rows remain) and every interpreted event, timestamp, amount, asset and fee matches the source.
6. **Save, import, process and check reports.** Save the mapping with `clams-cli connection configure --connection LABEL --mapping FILE`, run the import without `--preview` or `--mapping`, run `clams-cli journals process`, and verify `clams-cli report journal-entries` (and `holdings` / `realized-gains` for trades).

## Choose a starting point

Print an editable mapping for your installed CLI. Omit `--example` to see its field reference, or use `--json` alone for the reference and sample data together.

```sh
clams-cli config connection import --input exchange --example > deposits.mapping.json
```

| Your export | Value for `--input` | What the example maps |
| --- | --- | --- |
| Exchange statement | `exchange` | Minimal BTC deposits. Add `layouts` and `patterns` for withdrawals, trades or movements. |
| Gemini transaction history | `gemini` | Full-featured exchange CSV: `join` split Date/Time, `first_non_empty` IDs, bracketed currency/suffix `decimal` transforms, `quote_assets` (USD + DAI), `column_or_zero` fees, deposits with BTC fees, and `not_one_of` ignore rules. |
| Kraken BTC/USD ledger | `kraken` | Two-row trades (`paired_trade_leg`) paired by fill reference with fees in the asset charged. |
| Lightning node | `lightning` | Settled invoices in nested JSON. The field reference also covers payments, payment parts, forwards, channels and movements. |
| Bitcoin wallet | `onchain` | Transaction IDs and optional transaction bytes, block details and previous outputs. |
| Liquid wallet | `liquid` | Elements transaction IDs, transaction bytes, outputs, previous outputs and parent transactions. |
| Phoenix or River | `phoenix` or `river` | The column layouts used by the bundled importers. |

## How an exchange mapping works

An exchange mapping (`"format": "exchange"`, or omitted `format`) runs in two stages:

### Stage 1: Optional `layouts` (normalize messy CSV or JSON into canonical columns)

If the raw CSV already has clean headers, plain numbers and a single timestamp column, omit `layouts` and reference raw CSV headers directly.

When an export has preamble rows, split date/time columns, fallback ID columns, currency symbols, bracketed negatives, or multiple export variants, add `"layouts": [...]`. Each layout maps raw headers into canonical column names under `layouts[].columns`:

- **Dialect (`layouts[].dialect`)**: set `delimiter` (`"comma"`, `"semicolon"`, `"tab"`), `quote` (`"double"`, `"single"`, `"none"`), and `skip_rows` (`0` to `64` leading non-header lines; original byte offsets are preserved). All layouts share one dialect.
- **Layout matching**: if you declare multiple layouts, use `requires` and `excludes` header lists so **exactly one** layout matches any given file.
- **Column selectors** (each key in `layouts[].columns` becomes a canonical column name):
  - `{"column": "Header", "handling": "exact" | "trim", "optional": false, "values": {...}, "transform": ...}` — read one header.
  - `{"literal": "value"}` — emit a constant string for every row.
  - `{"composite": ["Col A", "Col B"]}` — combine two or more nonempty headers into a stable identity (fails a row if any component is empty).
  - `{"join": ["Date", "Time (UTC)"], "separator": " ", "handling": "trim", "transform": ...}` — join two or more headers with `separator` (default `""`). If **any** component is empty, `join` yields `""`, allowing `ignore` rules to skip blank/footer rows cleanly while non-ignored rows report missing fields.
  - `{"first_non_empty": ["Trade ID", "TxHash"], "handling": "trim", "values": {...}, "transform": ...}` — select the first nonempty cell in order.
- **Transforms (`transform`)**:
  - Timestamps: `"utc_date_time"`, `"unix_seconds"`, `"unix_milliseconds"`, or `{"format": "..."}` with a [chrono strftime](https://docs.rs/chrono/latest/chrono/format/strftime/index.html) format read as UTC, e.g. `{"format": "%m/%d/%Y, %I:%M:%S %p"}` for `12/25/2019, 7:00:00 AM` or `{"format": "%B %e, %Y %I:%M:%S %p"}` for `May 6, 2025 05:35:40 PM`. Numeric fields accept single digits. Time zone, offset and epoch fields (`%z`, `%Z`, `%+`, `%s`) and the variable-width fraction `%.f` are rejected; use `%.3f`, `%.6f` or `%.9f` for fractional seconds.
  - Decimals: `{"decimal": { ... }}` converts formatted numbers into plain decimal text (e.g. `"-1234.56"`):
    - `prefix` (e.g. `"$"`), `suffix` (e.g. `" BTC"`), `group_separator` (e.g. `","`), `decimal_separator` (default `"."`), `minus_sign` (default `"-"`).
    - `positive`: subset of `["unmarked", "plus", "plus_after_prefix"]` (default `["unmarked"]`).
    - `negative`: subset of `["minus", "minus_after_prefix", "trailing_minus", "brackets"]` (default `["minus"]`). Listing `"negative"` replaces the default, so write `["brackets", "minus"]` to accept both `($12.50)` and `-$12.50`.

**Important:** when `layouts` is present, `source_id`, `timestamp.selector`, `patterns[].all_of[].column`, and amount selectors MUST reference the **canonical column names defined in `layouts[].columns`**, not the raw CSV headers.

### Stage 2: `patterns` (classify each row and extract amounts)

Each row is matched against `patterns` (1 to 64 patterns):

- **Exactly one pattern must match each row.** Zero matches (`Unmatched`) or multiple matches (`Ambiguous`) become review rows. Design `all_of` predicates so patterns are mutually exclusive.
- **Predicates (`patterns[].all_of`)**: up to 8 predicates per pattern, each on a distinct column. Every predicate declares `"column"` and **exactly one** condition:
  - `"equals": "Buy"` — exact decoded string match.
  - `"not_equals": "Pending"` — exact mismatch.
  - `"one_of": ["Buy", "Sell"]` — matches any listed string (1 to 64 values).
  - `"not_one_of": ["BTC", "BTCUSD"]` — matches when the value is none of the listed strings (useful for catch-all `ignore` patterns on non-BTC symbols and blank footer rows).
  - `"non_empty": true | false` — matches nonempty (`true`) or empty (`false`) cells.
- **Event kinds (`patterns[].event.kind`)**:
  - `"managed_deposit"`: `gross_principal` (positive BTC before fees) + `fee` (BTC; zero, or positive `< gross_principal` to settle net custody `gross - fee`).
  - `"managed_withdrawal"`: `principal_excluding_fee` (positive BTC sent excluding fee) + `fee` (BTC).
  - `"managed_trade"`: `gross_sold` + `gross_bought` (one BTC leg, one quote leg) + `fee` (BTC or any declared quote asset).
  - `"managed_movement"`: `"movement": "deposit" | "withdrawal"` (fee-free quote asset) or `"mining_payout" | "interest_payout"` (fee-free BTC) + `amount`.
  - `"paired_trade_leg"`: two rows sharing `source_id` (signed `amount` + same-asset `fee`; see `--input kraken --example`).
  - `"ignore"`: skip matched non-economic, out-of-scope or summary/footer rows without creating review rows.
- **Amount selectors, signs and units**:
  - `selector`: `{"column": {"column": "col", "handling": "exact" | "trim"}}` for required amounts. On `fee` only, you can also use `{"column_or_zero": {"column": "fee_col", "handling": "exact" | "trim"}}` (blank cell = exact zero; malformed non-blank text still fails) or `"literal_zero"` (with `"sign": "unsigned"`).
  - `sign`: `"unsigned"` (no sign prefix), `"negative"` (requires leading `-`, rejects `-0`), or `"signed"` (`paired_trade_leg` only). Remember that a `decimal` transform turning `"($5.00)"` into `"-5.00"` needs `"sign": "negative"`.
  - `unit`: `"btc"` (up to 11 decimals), `"sat"` (up to 3), `"msat"` (integer), `"quote"` (decimal up to 28 decimals), `"quote_minor"` (integer matching exact catalogue precision).

Limits: mapping JSON up to 32 KiB, up to 64 patterns, 8 predicates per pattern, 64 values in `one_of`/`not_one_of`, 16 `quote_assets`, and `skip_rows` up to 64.

## Quote currencies and stablecoins

Declare fiat or stablecoin quote currencies at the top level of the mapping:

- **Single quote currency**: use `"quote_asset": {"code": "USD", "precision": 2}`.
- **Multiple quote currencies in one CSV** (for example USD and DAI): use `"quote_assets"` (up to 16 entries) and name `"asset": "USD"` or `"asset": "DAI"` on every `quote` / `quote_minor` amount and fee:

```json
"quote_assets": [
  {"code": "USD", "precision": 2},
  {"code": "DAI", "precision": 8}
]
```

Saving the mapping on a connection registers each fiat currency it quotes that the book lacks. A stablecoin must exist in the book's asset catalogue first; saving the mapping without it fails and prints the `asset add` command. For a USD-pegged stablecoin such as DAI, look up your USD asset ID with `clams-cli asset list` and register DAI with `--class stablecoin` and `--valuation fixed-quote`:

```sh
clams-cli asset add \
  --code DAI --label Dai --unit DAI \
  --precision 8 --display-precision 2 \
  --class stablecoin --valuation fixed-quote \
  --quote-asset <USD_ASSET_ID> --quote-value 1
```

Journals preserve exact DAI quantities (up to 28 decimal places), while lot cost basis and realized gains settle in USD via the fixed quote.

To inspect a complete real-world multi-currency mapping using `layouts`, `join`, `first_non_empty`, `decimal`, `quote_assets`, `column_or_zero`, deposit fees and `not_one_of`, print the bundled Gemini example:

```sh
clams-cli config connection import --input gemini --example
```

The Gemini, Kraken and node-invoice examples are also bundled templates: `clams-cli connection add custom --label Gemini --template gemini` saves the Gemini mapping without a file.

## Map a CSV exchange deposit

Save this sample as `deposits.csv`. Here the exchange reports the gross BTC amount and a separate fee. Its transfer ID stays the same when you export the same transfer again.

```csv
Transfer ID,Settled at,Action,Gross BTC,Fee BTC
dep-17,2025-01-01T00:00:00Z,credit,0.00125000,0
```

Replace the contents of `deposits.mapping.json` with this mapping. When adapting it, use the exact headers and values from your export.

```json
{
  "version": "1.0",
  "format": "exchange",
  "stream_id": "spot-transfers",
  "source_id": {"column": "Transfer ID", "handling": "exact"},
  "timestamp": {
    "selector": {"column": "Settled at", "handling": "exact"},
    "encoding": "rfc3339"
  },
  "patterns": [{
    "name": "BTC credit",
    "all_of": [{"column": "Action", "equals": "credit"}],
    "event": {
      "kind": "managed_deposit",
      "gross_principal": {
        "selector": {"column": {"column": "Gross BTC", "handling": "exact"}},
        "unit": "btc", "sign": "unsigned"
      },
      "fee": {
        "selector": {"column": {"column": "Fee BTC", "handling": "exact"}},
        "unit": "btc", "sign": "unsigned"
      }
    }
  }]
}
```

Keep the connection, `stream_id` and source ID stable across imports so overlapping exports identify the same event. Use a pattern for each meaning of a row. Exactly one pattern should match each row you want to book. Clams reports unmatched and ambiguous rows for review. Use `ignore` for a known non-economic row. For two-row trades, see the `kraken` example for how to pair a debit and a credit by fill reference.

Create the connection with its mapping, then preview. The connection saves the mapping, so every later import reads its exports the same way. The first import binds Bitcoin mainnet unless `--network` names another network.

```sh
clams-cli connection add custom --label "Example exchange" --mapping deposits.mapping.json
clams-cli connection import --connection "Example exchange" --input deposits.csv --preview --json
```

Check the preview against the source. This row should give one BTC deposit of 125,000 sats with zero fee and no review rows. If an amount is net of fees or uses a different unit, preview the edited draft with `--preview --mapping deposits.mapping.json`, then save it with `clams-cli connection configure --connection "Example exchange" --mapping deposits.mapping.json`. To write the events, run the import again without `--preview`. Then process the book and inspect its journal entries.

```sh
clams-cli connection import --connection "Example exchange" --input deposits.csv
clams-cli journals process
clams-cli report journal-entries
```

## Map a nested JSON invoice

Save this node export as `invoices.json`.

```json
{"records":[{"hash":"0000000000000000000000000000000000000000000000000000000000000001","status":"paid","received":{"msat":25001,"time_ms":1735689600123}}]}
```

Save the following as `invoices.mapping.json`. The keys in `columns` name Clams fields. Each selector on the right reads the source record. Here the node calls a settled invoice `paid`, reports the received amount in millisatoshis and timestamps it in Unix milliseconds.

```json
{
  "version": "1.0",
  "format": "lightning",
  "layouts": [{
    "json_records": "/records",
    "columns": {
      "kind": {"literal": "invoice"},
      "id": {"column": "hash"},
      "payment_hash": {"column": "hash"},
      "status": {"column": "status", "values": {"paid": "settled"}},
      "amount_msat": {"column": "/received/msat"},
      "settled_at": {"column": "/received/time_ms", "transform": "unix_milliseconds"}
    }
  }]
}
```

Set `json_records` to the JSON Pointer for the records in your export. Use `""` for a top-level array or record. A column can select a key directly or use a pointer relative to each record, such as `/received/msat`. For CSV, omit `json_records` and select headers. If a source has several CSV layouts, use `requires` and `excludes` to distinguish them so exactly one layout matches.

```sh
clams-cli connection add custom --label "Example node" --mapping invoices.mapping.json
clams-cli connection import --connection "Example node" --input invoices.json --preview --json
```

The preview should show one settled invoice for **25.001 sats**, with a settlement time of **2025-01-01 00:00:00.123 UTC**. Remove `--preview` to import it. For other Lightning exports, choose the corresponding `kind` from the `lightning` field reference. For example, a forward needs the incoming and outgoing channels and amounts. A channel's funding outpoint identifies it. Opening contributions and closing allocations need additional movement evidence.

## Import Bitcoin or Liquid transactions by ID

Generate an `onchain` or `liquid` mapping and point its `txid` column at your export's transaction hash. For wallet accounting, select the owning Bitcoin Address, Xpub or Descriptor connection, or the owning Liquid descriptor connection. A txid alone identifies a transaction. The wallet and its inputs and outputs establish what belongs to you.

These imports go into the wallet connection, which has no saved mapping, so pass `--mapping` (or `--template`) on each import. The wallet's configured network applies. Preview the mapping first. To look up missing transaction details during import, omit `--preview` and pass `--hydrate`, which uses the wallet's configured onchain source. For example, with a Bitcoin wallet named `Savings`:

```sh
clams-cli connection import --connection "Savings" \
  --mapping onchain.mapping.json --input transactions.csv --hydrate
```

For Liquid, an offline first import into a wallet that has not synced binds Liquid mainnet; pass `--liquid-genesis HASH` for another Liquid network. Confidential asset IDs and values require wallet evidence to resolve them.

## Share your mapping

Distribute the mapping JSON (including `"version": "1.0"`) and a small synthetic input with its expected preview. Another user can pass the JSON directly to `--mapping`. To give the mapping an installable name, put the same JSON in a TOML template manifest. This shell example packages the exchange mapping above.

```sh
{
  printf '%s\n' 'id = "example-deposits"' 'version = "1.0.0"' \
    'world = "clams:csv-template/csv-template@1.0.0"' "mapping = '''"
  cat deposits.mapping.json
  printf '%s\n' "'''"
} > example-deposits.toml
clams-cli plugin install ./example-deposits.toml --yes
clams-cli connection add custom --label "Example exchange" --template example-deposits
```

The template contains mapping data and requires no executable plugin. Keep account identifiers, wallet keys and real transaction histories out of the samples you share.
