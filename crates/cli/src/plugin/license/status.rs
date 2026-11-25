#![doc = r" Inspects stored plugin licenses and displays parsed unverified `clams-license v1` claims and expiry windows offline."]

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use clams_engine::plugins::{
    InstalledPlugin, StoredLicenseInfo, installed_plugin, installed_plugins, list_stored_licenses,
};
use clams_journal::plugin::PluginId;
use clams_ledger::{DateTime, Utc};
use serde_json::{Value, json};

use crate::args::plugin::LicenseStatusArgs;
use crate::storage::{CliResult, Output, record_output};

pub(crate) fn now_unix_seconds() -> i64 {
    let Ok(elapsed) = SystemTime::now().duration_since(UNIX_EPOCH) else {
        return 0;
    };
    i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
}

fn format_timestamp(seconds: i64) -> String {
    DateTime::<Utc>::from_timestamp(seconds, 0)
        .map_or_else(|| seconds.to_string(), |at| at.to_rfc3339())
}

pub(crate) fn license_entry_json(info: &StoredLicenseInfo) -> Value {
    let claims = info.claims.as_ref();
    json!({
        "term": info.term.to_string(),
        "tax_year": info.term.tax_year(),
        "status": info.validity.as_str(),
        "license_id": claims.and_then(|c| c.license_id.as_deref()),
        "account": claims.and_then(|c| c.account.as_deref()),
        "not_before": claims.and_then(|c| c.not_before).map(format_timestamp),
        "not_after": claims.and_then(|c| c.not_after).map(format_timestamp),
    })
}

pub(crate) fn format_license_line(info: &StoredLicenseInfo) -> String {
    let mut parts = vec![format!("{} ({})", info.term, info.validity.as_str())];
    if let Some(claims) = &info.claims {
        if let Some(not_after) = claims.not_after {
            parts.push(format!("expires {}", format_timestamp(not_after)));
        }
        if let Some(account) = &claims.account {
            parts.push(format!("account {account}"));
        }
    }
    parts.join(", ")
}

fn plugin_status_entry(
    directory: &Path,
    installed: &InstalledPlugin,
    now: i64,
) -> CliResult<(String, Value)> {
    let manifest = installed.manifest();
    let id = manifest.id();
    let stored = list_stored_licenses(directory, id, now)?;
    let required = manifest.license();
    let summary = if stored.is_empty() {
        if let Some(req) = required {
            format!(
                "{id}: missing ({} license from {}); run `clams-cli plugin license fetch --plugin {id}` or `plugin license login --plugin {id}`",
                req.scope(),
                req.server()
            )
        } else {
            format!("{id}: no license required")
        }
    } else {
        let items: Vec<String> = stored.iter().map(format_license_line).collect();
        format!("{id}: {}", items.join("; "))
    };
    let value = json!({
        "plugin": id.as_str(),
        "required": required.map(|req| json!({
            "server": req.server().to_string(),
            "scope": req.scope().as_str(),
        })),
        "licenses": stored.iter().map(license_entry_json).collect::<Vec<_>>(),
    });
    Ok((summary, value))
}

pub(super) fn run(args: &LicenseStatusArgs, directory: &Path) -> CliResult<Output> {
    let now = now_unix_seconds();
    let targets: Vec<InstalledPlugin> = if let Some(raw_id) = &args.plugin {
        let id: PluginId = raw_id.parse()?;
        let installed = installed_plugin(directory, &id)?.ok_or_else(|| {
            format!(
                "plugin {id} is not installed; run clams-cli plugin list to see installed plugins"
            )
        })?;
        vec![installed]
    } else {
        installed_plugins(directory)?
            .into_iter()
            .filter(|installed| installed.manifest().license().is_some())
            .collect()
    };
    let mut lines = Vec::with_capacity(targets.len());
    let mut entries = Vec::with_capacity(targets.len());
    for installed in &targets {
        let (line, entry) = plugin_status_entry(directory, installed, now)?;
        lines.push(line);
        entries.push(entry);
    }
    let message = if lines.is_empty() {
        "No installed plugins require a license.".to_owned()
    } else {
        lines.join("\n")
    };
    record_output(
        message,
        json!({
            "schema": "clams.plugin-license-status.v1",
            "plugins": entries,
        }),
    )
}
