#![doc = "Fetches, logs in for, and inspects licenses of installed paid plugins."]

pub(crate) mod status;

use std::io::{IsTerminal as _, Read as _};
use std::path::Path;
use std::time::{Duration, Instant};

use clams_engine::CancellationToken;
use clams_engine::plugins::{
    MAX_LICENSE_KEY_BYTES, begin_license_login, fetch_plugin_license, poll_license_login,
};
use clams_journal::plugin::PluginId;
use serde_json::json;

use crate::args::plugin::{LicenseFetchArgs, LicenseLoginArgs, LicenseStatusArgs};
use crate::presentation;
use crate::storage::{CliResult, Output, record_output};

#[doc = "Room for surrounding whitespace, such as a trailing newline, beyond the key's own bound."]
const WHITESPACE_BYTES: usize = 64;

pub(super) fn fetch(args: &LicenseFetchArgs, directory: &Path) -> CliResult<Output> {
    let plugin: PluginId = args.plugin.parse()?;
    let key = read_key(args, &plugin)?;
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

pub(super) fn login(args: &LicenseLoginArgs, directory: &Path) -> CliResult<Output> {
    let plugin: PluginId = args.plugin.parse()?;
    let start = begin_license_login(directory, &plugin, args.tax_year)?;
    crate::connection::authorize::present_browser_url(
        &format!("license login for plugin {plugin}"),
        &start.authorization_url,
        args.browser.no_open_browser,
    )?;
    let deadline = Instant::now()
        .checked_add(Duration::from_secs(args.browser.timeout_seconds()))
        .ok_or("--timeout-seconds exceeds the representable deadline")?;
    let cancellation = CancellationToken::default();
    let fetched = poll_license_login(directory, &start, deadline, &cancellation)?;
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
            "schema": "clams.plugin-license-login.v1",
            "plugin": plugin.as_str(),
            "server": fetched.server,
            "scope": fetched.scope.as_str(),
            "tax_year": fetched.term.tax_year(),
            "replaced": fetched.replaced,
        }),
    )
}

pub(super) fn inspect_status(args: &LicenseStatusArgs, directory: &Path) -> CliResult<Output> {
    status::run(args, directory)
}

fn read_key(args: &LicenseFetchArgs, plugin: &PluginId) -> CliResult<Vec<u8>> {
    let maximum = MAX_LICENSE_KEY_BYTES.saturating_add(WHITESPACE_BYTES);
    if let Some(path) = args.key_file.as_deref() {
        return crate::connection::config_file::read_bytes(path, "license key file", maximum);
    }
    if args.key_stdin {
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
        return Ok(bytes);
    }
    if !std::io::stdin().is_terminal() {
        return Err(
            "no license key source given and standard input is not an interactive terminal; pass --key-file FILE or --key-stdin"
                .into(),
        );
    }
    presentation::prompt_secret_tty(&format!("License key for plugin {plugin}: "), maximum)
}
