# Create a custom import mapping

A mapping is a JSON file that tells Clams how to read a wallet, exchange or node export. Start with a small sample that includes a row of each kind you want to import. Identify the source's stable record IDs, what each amount measures, its unit and when the event settled. You can try the examples below in a book initialized with `clams-cli setup`.

## Choose a starting point

Print an editable mapping for your installed CLI. Omit `--example` to see its field reference, or use `--json` alone for the reference and sample data together.

```sh
clams-cli config connection import custom --input exchange --example > deposits.mapping.json
```

| Your export | Value for `--input` | What the example maps |
| --- | --- | --- |
| Exchange statement | `exchange` | BTC deposits. Add patterns for withdrawals, trades or other movements. |
| Kraken BTC/USD ledger | `kraken` | Two trade legs with one fill reference and fees in the asset charged. |
| Lightning node | `lightning` | Settled invoices in nested JSON. The field reference also covers payments, payment parts, forwards, channels and movements. |
| Bitcoin wallet | `onchain` | Transaction IDs and optional transaction bytes, block details and previous outputs. |
| Liquid wallet | `liquid` | Elements transaction IDs, transaction bytes, outputs, previous outputs and parent transactions. |
| Phoenix or River | `phoenix` or `river` | The column layouts used by the bundled importers. |

## Map a CSV exchange deposit

Save this sample as `deposits.csv`. Here the exchange reports the gross BTC amount and a separate fee. Its transfer ID stays the same when you export the same transfer again.

```csv
Transfer ID,Settled at,Action,Gross BTC,Fee BTC
dep-17,2025-01-01T00:00:00Z,credit,0.00125000,0
```

Replace the contents of `deposits.mapping.json` with this mapping. When adapting it, use the exact headers and values from your export.

```json
{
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

Create the connection once, then preview. Use the Bitcoin network that applies to your data. These examples use mainnet.

```sh
clams-cli connection add custom --label "Example exchange"
clams-cli connection import custom --connection "Example exchange" --network bitcoin \
  --mapping deposits.mapping.json --input deposits.csv --preview --json
```

Check the preview against the source. This row should give one BTC deposit of 125,000 sats with zero fee and no review rows. If an amount is net of fees or uses a different unit, adjust the mapping before importing. To write the events, run the import again without `--preview`. Then process the book and inspect its journal entries.

```sh
clams-cli connection import custom --connection "Example exchange" --network bitcoin \
  --mapping deposits.mapping.json --input deposits.csv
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
clams-cli connection add custom --label "Example node"
clams-cli connection import custom --connection "Example node" --network bitcoin \
  --mapping invoices.mapping.json --input invoices.json --preview --json
```

The preview should show one settled invoice for **25.001 sats**, with a settlement time of **2025-01-01 00:00:00.123 UTC**. Remove `--preview` to import it. For other Lightning exports, choose the corresponding `kind` from the `lightning` field reference. For example, a forward needs the incoming and outgoing channels and amounts. A channel's funding outpoint identifies it. Opening contributions and closing allocations need additional movement evidence.

## Import Bitcoin or Liquid transactions by ID

Generate an `onchain` or `liquid` mapping and point its `txid` column at your export's transaction hash. For wallet accounting, select the owning Bitcoin Address, Xpub or Descriptor connection, or the owning Liquid descriptor connection. A txid alone identifies a transaction. The wallet and its inputs and outputs establish what belongs to you.

Preview the mapping first. To look up missing transaction details during import, omit `--preview` and pass `--hydrate` with the label or ID of a saved chain source. For example, with a Bitcoin wallet named `Savings` and a Bitcoin source named `My Bitcoin source`:

```sh
clams-cli connection import custom --connection "Savings" --network bitcoin \
  --mapping onchain.mapping.json --input transactions.csv --hydrate "My Bitcoin source"
```

For Liquid, use `--liquid-genesis HASH` when the connection has no bound genesis yet and select a Liquid source for hydration. Confidential asset IDs and values require wallet evidence to resolve them.

## Share your mapping

Distribute the mapping JSON and a small synthetic input with its expected preview. Another user can pass the JSON directly to `--mapping`. To give the mapping an installable name, put the same JSON in a TOML template manifest. This shell example packages the exchange mapping above.

```sh
{
  printf '%s\n' 'id = "example-deposits"' 'version = "1.0.0"' \
    'world = "clams:csv-template/csv-template@1.0.0"' "mapping = '''"
  cat deposits.mapping.json
  printf '%s\n' "'''"
} > example-deposits.toml
clams-cli plugin install ./example-deposits.toml --yes
clams-cli connection import custom --connection "Example exchange" --network bitcoin \
  --template example-deposits --input deposits.csv --preview --json
```

The template contains mapping data and requires no executable plugin. Keep account identifiers, wallet keys and real transaction histories out of the samples you share.
