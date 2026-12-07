#![doc = "Human-readable rendering for the `clams status` readiness summary."]

use std::fmt::Write as _;

use super::BookSummary;
use crate::{storage::CliResult, table};

pub(super) fn human(summary: &BookSummary<'_>) -> CliResult<String> {
    let connections_text = connections_line(summary);
    let journals_text = match summary.journals.generation {
        Some(generation) => format!(
            "{} (generation {generation}, {} journal(s), {} issue(s))",
            summary.journals.state, summary.journals.journal_count, summary.journals.issue_count,
        ),
        None => summary.journals.state.to_owned(),
    };
    let metadata_text = if summary.metadata.orphaned > 0 {
        format!(
            "{} event(s) ({} orphaned — inspect with `clams metadata list --orphaned`)",
            summary.metadata.total, summary.metadata.orphaned
        )
    } else {
        format!("{} event(s)", summary.metadata.total)
    };
    let rates_text = match summary.rates {
        Some(rate) => format!(
            "{} ({}; latest {})",
            rate.pair,
            rate.status,
            crate::rates::hour_text(rate.latest),
        ),
        None => "unset".to_owned(),
    };
    let mut fields = vec![
        vec![
            "Book".to_owned(),
            format!("ready ({})", summary.root.display()),
        ],
        vec![
            "Reporting fiat".to_owned(),
            summary.reporting_fiat.unwrap_or("unset").to_owned(),
        ],
        vec!["Lot method".to_owned(), summary.method.to_owned()],
        vec!["Connections".to_owned(), connections_text],
        vec!["Journals".to_owned(), journals_text],
        vec!["Metadata".to_owned(), metadata_text],
    ];
    if summary.inactive_transfer_links > 0 {
        fields.push(vec![
            "Transfer links".to_owned(),
            format!(
                "{} inactive (inspect with `clams journals transfer list --inactive`)",
                summary.inactive_transfer_links
            ),
        ]);
    }
    fields.push(vec!["Rates".to_owned(), rates_text]);
    fields.push(vec![
        "Customizations".to_owned(),
        customizations_line(summary.customizations),
    ]);
    let mut text = table::fields(&fields);
    write!(text, "\nNext: {}", summary.next)?;
    if summary.next == "clams report balance-sheet"
        && let Some(selector) = summary.connections.first_lightning_selector.as_deref()
    {
        write!(
            text,
            "\nLightning P&L: clams report lightning-pnl {selector}"
        )?;
    }
    Ok(text)
}

fn connections_line(summary: &BookSummary<'_>) -> String {
    let c = summary.connections;
    let mut parts = vec![
        format!("{} synced", c.synced),
        format!("{} never synced", c.never_synced),
        format!("{} import-only", c.import_only),
        format!("{} unconfigured", c.unconfigured),
    ];
    if c.sync_failed > 0 {
        parts.push(format!("{} sync failed", c.sync_failed));
    }
    if c.needs_authorization > 0 {
        parts.push(format!("{} needs authorization", c.needs_authorization));
    }
    if c.needs_credentials > 0 {
        parts.push(format!("{} needs credentials", c.needs_credentials));
    }
    format!("{} active ({})", c.total, parts.join(", "))
}

fn customizations_line(custom: &super::CustomizationsSummary) -> String {
    let mut parts = Vec::new();
    if custom.gains_policy_count > 0 {
        parts.push(format!(
            "{} gains policy period(s)",
            custom.gains_policy_count
        ));
    }
    if custom.custom_account_count > 0 {
        parts.push(format!("{} custom account(s)", custom.custom_account_count));
    }
    if custom.connection_policy_count > 0 {
        parts.push(format!(
            "{} connection policy(s)",
            custom.connection_policy_count
        ));
    }
    if custom.designation_count > 0 {
        parts.push(format!("{} lot designation(s)", custom.designation_count));
    }
    if custom.tor_proxy_configured {
        parts.push("Tor proxy enabled".to_owned());
    }
    if custom.installed_plugin_count > 0 {
        parts.push(format!(
            "{} installed plugin(s)",
            custom.installed_plugin_count
        ));
    }
    if parts.is_empty() {
        "defaults (run `clams config guide` for options)".to_owned()
    } else {
        parts.join(", ")
    }
}
