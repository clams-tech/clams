#![doc = "Offline customization guide summarizing optional Clams accounting, privacy and reporting features."]

use serde_json::json;

use super::reference::{Reference, field, reference};

#[doc = "Returns the structured customization guide served by `clams config guide`."]
pub(super) fn customization_guide() -> Reference {
    reference(
        "Optional Clams book customizations an agent can discuss with the user after basic setup. All settings are stored locally in the book and can be changed at any time.",
        vec![
            field(
                "reporting_currency_and_gains_policy",
                "optional customization",
                false,
                "Choose reporting fiat (USD, EUR, AUD, GBP, CAD, etc.) and one or more dated cost-basis methods (fifo, lifo, hifo, lofo, average-cost, specific-identification, periodic-average, portfolio-proportional, tax-optimized), plus --scope custody, --match (same-day / days-after:N / days-before:N), --loss-deferral BEFORE:AFTER, --long-term THRESHOLD and --tz. Configure with `clams settings set` and inspect with `clams settings get`.",
            ),
            field(
                "lot_designations",
                "optional customization",
                false,
                "When using specific-identification, assign exact acquisition lots to disposals with `clams designation set` and allocate inventory across custody boundaries at policy cutovers with `clams designation cutover set`.",
            ),
            field(
                "custom_chart_and_account_remaps",
                "optional customization",
                false,
                "Move activity out of `Uncategorized Income` and `Uncategorized Expense` into a categorized P&L: review inflows/outflows with `clams report flows` and `clams journals list --account \"Uncategorized Income\"`, add custom subaccounts (for example Expenses -> Travel or Income -> Consulting) with `clams chart add`, bulk-remap matching postings by connection, tag, kind, date range or note with `clams metadata account remap --from-account ... --to-account ... --dry-run`, or remap one posting line with `clams metadata account set`.",
            ),
            field(
                "event_metadata_and_classifications",
                "optional customization",
                false,
                "Attach notes, tags, report exclusions, manual BTC-fiat rate overrides, tax treatments (non-realization, write-off, carryover-basis) and third-party custody classifications using `clams metadata set` and `clams metadata custody set`. Manage tags across the book with `clams metadata tag list/rename/delete`.",
            ),
            field(
                "manual_transfer_links",
                "optional customization",
                false,
                "Link outgoing and incoming legs across wallets or exchanges that could not be matched automatically so they move cost basis instead of triggering a disposal. Use `clams journals transfer link` and inspect with `clams journals transfer list`.",
            ),
            field(
                "connection_policies_and_issue_resolution",
                "optional customization",
                false,
                "Resolve accounting review issues (unknown spends, channel opens/closes, liquidity fees, ownership choices) per item with `clams journals issues resolve` or in bulk with `clams connection policy set` (see `clams config connection policy set`).",
            ),
            field(
                "privacy_and_onchain_backends",
                "optional customization",
                false,
                "Route supported `.onion` sync targets through a local Tor SOCKS5 proxy (`clams settings set --tor-proxy socks5h://127.0.0.1:9050`; clearnet targets connect directly) and connect to your own Electrum, Esplora or Bitcoin Core RPC node (`clams onchain add --help`).",
            ),
            field(
                "plugins_and_csv_templates",
                "optional customization",
                false,
                "Install sandboxed connector plugins (exchanges/services), report export plugins (jurisdiction tax forms via `clams report export`) and reusable CSV mapping templates with `clams plugin install` (inspect with `clams plugin list` and `clams plugin get ID`).",
            ),
            field(
                "backups_and_exports",
                "optional customization",
                false,
                "Create verified offline book backups with `clams backup FILE` (restore with `clams restore FILE DEST_DIR`), and export reports that support `--output` to CSV or PDF via `--output FILE.csv` or `--output FILE.pdf` (`report lightning-pnl` supports PDF; `report flows` writes JSON or text).",
            ),
        ],
        examples(),
    )
}

fn examples() -> serde_json::Value {
    json!({
        "reporting_currency_and_gains_policy": [
            "clams settings get --json",
            "clams settings set --fiat USD --method fifo",
            "clams settings set --method average-cost --effective-from 2026-01-01T00:00:00Z --tz UTC"
        ],
        "lot_designations": [
            "clams designation list --json",
            "clams designation set --help",
            "clams designation cutover set --help"
        ],
        "custom_chart_and_account_remaps": [
            "clams report flows --json",
            "clams journals list --account \"Uncategorized Income\" --count --json",
            "clams chart list --json",
            "clams chart add --key income.consulting --label \"Consulting Income\" --parent \"Income\"",
            "clams metadata account remap --from-account \"Uncategorized Income\" --to-account \"Consulting Income\" --connection \"My Node\" --dry-run",
            "clams metadata account set <JOURNAL_ID> --line <LINE_ID> --account \"Consulting Income\""
        ],
        "event_metadata_and_classifications": [
            "clams metadata set <EVENT_ID> --note \"Client invoice\" --tag business",
            "clams metadata custody set --help",
            "clams metadata tag list --json"
        ],
        "manual_transfer_links": [
            "clams journals transfer list --json",
            "clams journals transfer link --help"
        ],
        "connection_policies_and_issue_resolution": [
            "clams journals issues list --json",
            "clams journals issues resolve --help",
            "clams config connection policy set"
        ],
        "privacy_and_onchain_backends": [
            "clams settings set --tor-proxy socks5h://127.0.0.1:9050",
            "clams onchain list --json",
            "clams onchain add --help"
        ],
        "plugins_and_csv_templates": [
            "clams plugin list --json",
            "clams plugin install --help",
            "clams report export --help"
        ],
        "backups_and_exports": [
            "clams backup ./clams-backup.db",
            "clams report balance-sheet --output balance-sheet.pdf"
        ]
    })
}
