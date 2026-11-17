#![doc = "Fetches the license of an installed paid plugin with a key read from a file or stdin, which goes only to the plugin's license server and is never stored or printed."]

use std::io::Read as _;
use std::path::Path;

use clams_engine::plugins::{MAX_LICENSE_KEY_BYTES, fetch_plugin_license};
use clams_journal::plugin::PluginId;
use serde_json::json;

use crate::args::plugin::LicenseFetchArgs;
use crate::storage::{CliResult, Output, record_output};

#[doc = "Room for surrounding whitespace, such as a trailing newline, beyond the key's own bound."]
const WHITESPACE_BYTES: usize = 64;

pub(super) fn fetch(args: &LicenseFetchArgs, directory: &Path) -> CliResult<Output> {
    let plugin: PluginId = args.plugin.parse()?;
    let key = read_key(args)?;
    let fetched = fetch_plugin_license(directory, &plugin, args.tax_year, &key)?;
    drop(key);
    let verb = if fetched.replaced {
        "Replaced"
    } else {
        "Stored"
    };
    record_output(
        format!(
            "{verb} the license of plugin {plugin} for {} from {}",
            fetched.term, fetched.server
        ),
        json!({
            "schema": "clams.plugin-license-fetch.v1",
            "plugin": plugin.as_str(),
            "server": fetched.server,
            "scope": fetched.scope.as_str(),
            "tax_year": fetched.term.tax_year(),
            "replaced": fetched.replaced,
        }),
    )
}

fn read_key(args: &LicenseFetchArgs) -> CliResult<Vec<u8>> {
    let maximum = MAX_LICENSE_KEY_BYTES.saturating_add(WHITESPACE_BYTES);
    if let Some(path) = args.key_file.as_deref() {
        return crate::connection::config_file::read_bytes(path, "license key file", maximum);
    }
    let mut bytes = Vec::new();
    std::io::stdin()
        .lock()
        .take(u64::try_from(maximum)?.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() > maximum {
        return Err(
            format!("the license key on stdin exceeds the {maximum}-byte input limit").into(),
        );
    }
    Ok(bytes)
}
