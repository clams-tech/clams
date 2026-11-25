#![doc = "Log events the engine emits for the CLI's redacted log; field names follow its masking rules."]

use std::{error::Error, time::Instant};

#[doc = "Logs one provider request batch at debug level: its size, duration and whether it answered."]
pub(crate) fn provider_batch(
    provider: &'static str,
    request_count: usize,
    started: Instant,
    answered: bool,
) {
    tracing::debug!(
        provider,
        request_count,
        elapsed_ms = elapsed_ms(started),
        outcome = if answered { "answered" } else { "failed" },
        "provider batch"
    );
}

#[doc = "Logs, at warn level, the full error a sync failure was reduced to its generic `code` from."]
pub(crate) fn sync_failure(code: &'static str, error: &(dyn Error + 'static)) {
    tracing::warn!(code, error, "connection sync failure");
}

#[doc = "The `snake_case` name a value serializes to, as the sync JSON shows it."]
pub(crate) fn wire_name(value: impl serde::Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(name)) => name,
        Ok(other) => other.to_string(),
        Err(error) => format!("unnamed ({error})"),
    }
}

#[doc = "Logs one report plugin render: the plugin, its duration and, on failure, its error."]
pub(crate) fn report_render(
    plugin: &clams_journal::plugin::PluginId,
    started: Instant,
    error: Option<&clams_plugin_host::PluginError>,
) {
    tracing::info!(
        plugin = %plugin,
        elapsed_ms = elapsed_ms(started),
        outcome = if error.is_some() { "failed" } else { "rendered" },
        error = error.map(as_error),
        "report plugin rendered"
    );
}

#[doc = "`error` as a trait object, so a log field records its whole source chain."]
pub(crate) fn as_error<E: Error + 'static>(error: &E) -> &(dyn Error + 'static) {
    error
}

#[doc = "Milliseconds since `started`, saturating."]
pub(crate) fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}
