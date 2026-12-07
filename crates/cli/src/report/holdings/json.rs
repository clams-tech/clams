#![doc = "Serializes typed holdings receipts with exact quantities and explicit unknown values."]

use std::collections::BTreeMap;

use clams_ledger::ConnectionId;
use clams_reports::holdings::{HoldingGain, HoldingsValuation};
use serde_json::{Value, json};

use crate::report::fiat::{RateRecovery, rate_recovery};
use crate::report::lots::json::{
    amount_json, basis_json, coverage_json, key_json, origin_json, scope_json, signed_json,
};
use crate::storage::CliResult;

pub(super) fn receipt(
    read: &clams_engine::EngineRead<'_>,
    receipt: &clams_engine::HoldingsReceipt,
    labels: &BTreeMap<ConnectionId, String>,
    summary_only: bool,
) -> CliResult<Value> {
    let report = &receipt.report;
    let context = report.context();
    let recovery = rate_recovery(
        read,
        &receipt.fiat,
        &receipt.market_rate,
        Some("clams report holdings"),
    )?;
    let rows = if summary_only {
        Vec::new()
    } else {
        report.rows().iter().map(row_json).collect()
    };
    Ok(json!({
        "network": receipt.network,
        "fiat": receipt.fiat.as_str(),
        "market_rate": market_rate_json(&receipt.market_rate, &recovery),
        "next_command": recovery.next_command,
        "scope": scope_json(report.scope()),
        "selection_policy": report.policy().as_str(),
        "gains_policies": crate::report::gains_policy::schedule_json(&receipt.policy),
        "origin": origin_json(report.origin()),
        "cursor": report.cursor().map(key_json),
        "generation": receipt.generation.generation,
        "history_gaps": receipt.history_gaps,
        "history_gap_quantity": amount_json(receipt.history_gap_quantity),
        "history_gap_wallets": receipt.history_gap_wallets.iter().map(|wallet| {
            let label = labels.get(&wallet.connection_id);
            let target = label.map_or_else(
                || wallet.connection_id.to_string(),
                |name| {
                    if name.contains(char::is_whitespace) {
                        format!("'{name}'")
                    } else {
                        name.clone()
                    }
                },
            );
            json!({
                "connection_id": wallet.connection_id.to_string(),
                "connection_label": label,
                "gap_count": wallet.gap_count,
                "quantity": amount_json(wallet.quantity),
                "next_action": format!("clams connection get {target}"),
            })
        }).collect::<Vec<_>>(),
        "snapshot": context.snapshot.as_str(),
        "cutoff": context.as_of.to_rfc3339(),
        "status": report.history_status().as_str(),
        "coverage": coverage_json(&context.coverage),
        "root_revision": receipt.root_revision,
        "valuation": report.valuation().map(valuation_json),
        "total_rows": report.total_rows(),
        "rows": rows,
        "custody": report.custody().iter().map(|position| json!({
            "custody_id": position.custody_id.as_str(),
            "quantity": amount_json(position.quantity),
        })).collect::<Vec<_>>(),
        "connections": receipt.connections.iter().map(|connection| json!({
            "connection_id": connection.connection_id.to_string(),
            "connection_label": labels.get(&connection.connection_id),
            "quantity": amount_json(connection.quantity),
        })).collect::<Vec<_>>(),
        "totals": totals_json(report.totals()),
    }))
}

fn row_json(row: &clams_reports::holdings::HoldingRow) -> Value {
    let acquisition = row.lot().acquisition();
    json!({
        "acquisition": {
            "key": key_json(acquisition.key()),
            "recognized_at": acquisition.recognized_at().to_rfc3339(),
            "pool_id": acquisition.pool().as_str(),
            "evidence": acquisition.evidence().as_str(),
            "custody_id": acquisition.custody_id().as_str(),
            "quantity": amount_json(acquisition.quantity()),
            "basis": basis_json(acquisition.basis()),
        },
        "remaining_quantity": amount_json(row.lot().remaining_quantity()),
        "remaining_basis": basis_json(row.basis()),
        "value": row.value().map(amount_json),
        "gain": row.gain().map(gain_json),
    })
}

fn totals_json(totals: &clams_reports::holdings::HoldingsTotals) -> Value {
    json!({
        "quantity": amount_json(totals.quantity()),
        "known_basis": amount_json(totals.known_basis()),
        "unknown_basis_quantity": amount_json(totals.unknown_basis_quantity()),
        "custody_quantity": amount_json(totals.custody_quantity()),
        "in_transit_quantity": amount_json(totals.in_transit_quantity()),
        "total_value": totals.total_value().map(amount_json),
        "unknown_basis_value": totals.unknown_basis_value().map(amount_json),
        "known_gain": totals.known_gain().map(gain_json),
        "known_return_percent": totals.known_return_percent().map(|percent| percent.to_string()),
        "known_gain_quantity": amount_json(totals.known_gain_quantity()),
    })
}

fn valuation_json(value: &HoldingsValuation) -> Value {
    json!({
        "scope": scope_json(&value.scope), "quantity": amount_json(value.quantity),
        "as_of": value.as_of.to_rfc3339(), "snapshot": value.snapshot.as_str(),
        "total": amount_json(value.total), "evidence": value.evidence.as_str(),
    })
}

fn gain_json(gain: HoldingGain) -> Value {
    match gain {
        HoldingGain::Gain(amount) => signed_json("gain", amount),
        HoldingGain::Loss(amount) => signed_json("loss", amount),
        _ => Value::Null,
    }
}

fn market_rate_json(lookup: &clams_engine::rates::RateLookup, recovery: &RateRecovery) -> Value {
    use clams_engine::rates::RateLookup;
    match lookup {
        RateLookup::Found(rate) => json!({
            "status": "found",
            "rate": crate::rates::rate_json(rate),
            "age_hours": null,
            "latest_rate_at": recovery.latest_rate_at,
            "upstream_lag": false,
        }),
        RateLookup::Stale { rate, age_hours } => json!({
            "status": "stale",
            "rate": crate::rates::rate_json(rate),
            "age_hours": age_hours,
            "latest_rate_at": recovery.latest_rate_at,
            "upstream_lag": recovery.upstream_lag,
        }),
        RateLookup::Missing => json!({
            "status": "missing",
            "rate": null,
            "age_hours": null,
            "latest_rate_at": recovery.latest_rate_at,
            "upstream_lag": false,
        }),
        _ => json!({
            "status": "unknown",
            "rate": null,
            "age_hours": null,
            "latest_rate_at": recovery.latest_rate_at,
            "upstream_lag": false,
        }),
    }
}
