#![doc = "`plugin update`: installs newer versions of plugins from the URLs they were installed from, after you approve the origins each new version may contact."]

use std::fmt::Write as _;
use std::io::IsTerminal as _;
use std::path::Path;

use clams_engine::plugins::{InstalledPlugin, RemotePlugin, Signer, installed_plugins};
use clams_journal::plugin::PluginId;
use serde_json::{Value, json};

use super::{access, admit_signer, license_json, license_text, origins};
use crate::args::plugin::UpdateArgs;
use crate::args::removal::ConfirmArgs;
use crate::presentation::confirm_removal;
use crate::storage::{CliResult, Output, record_output};
use crate::write_status::WriteStatus;

#[doc = "One installed plugin and what its source serves now."]
struct Checked {
    installed: InstalledPlugin,
    remote: RemotePlugin,
    signer: Signer,
}

#[doc = "One plugin whose update check or download failed without aborting the remaining plugins."]
struct UpdateFailure {
    plugin: PluginId,
    source: Option<String>,
    error: String,
}

impl UpdateFailure {
    fn json(&self) -> Value {
        json!({
            "plugin": self.plugin.as_str(),
            "source": self.source,
            "error": self.error,
        })
    }

    fn summary(&self) -> String {
        format!("{}: {}", self.plugin, self.error)
    }
}

impl Checked {
    #[doc = "Origins the served version may contact that the installed version may not."]
    fn added_origins(&self) -> Vec<String> {
        let installed = origins(self.installed.manifest());
        origins(self.remote.manifest())
            .into_iter()
            .filter(|origin| !installed.contains(origin))
            .collect()
    }

    #[doc = "Whether the served version names another license server or scope than the installed one."]
    fn license_changed(&self) -> bool {
        self.remote.manifest().license() != self.installed.manifest().license()
    }

    fn newer(&self) -> bool {
        self.remote.manifest().version() > self.installed.manifest().version()
    }

    fn report(&self, updated: bool) -> Value {
        let installed = self.installed.manifest();
        json!({
            "plugin": installed.id().as_str(),
            "installed_version": installed.version().to_string(),
            "available_version": self.remote.manifest().version().to_string(),
            "kind": self.remote.manifest().kind().as_str(),
            "interface": self.remote.manifest().interface(),
            "origins": origins(self.remote.manifest()),
            "added_origins": self.added_origins(),
            "license": license_json(self.remote.manifest()),
            "license_changed": self.license_changed(),
            "source": self.installed.source().map(ToString::to_string),
            "publisher": match &self.signer {
                Signer::Publisher(key) => Some(key.as_str()),
                Signer::Unsigned | _ => None,
            },
            "updated": updated,
        })
    }

    fn summary(&self) -> String {
        let remote = self.remote.manifest();
        let added = self.added_origins();
        let change = if added.is_empty() {
            "no new origins".to_owned()
        } else {
            format!("NEW origins {}", added.join(", "))
        };
        let license = if self.license_changed() {
            format!(", NEW license terms: {}", license_text(remote))
        } else {
            String::new()
        };
        format!(
            "plugin {} {} to {} ({}), {} ({change}{license})",
            remote.id(),
            self.installed.manifest().version(),
            remote.version(),
            self.signer,
            access(remote)
        )
    }
}

#[doc = "The installed plugins to check: the one named, or every plugin installed from a URL."]
fn targets(selected: Option<&String>, directory: &Path) -> CliResult<Vec<InstalledPlugin>> {
    let installed = installed_plugins(directory)?;
    let Some(selected) = selected else {
        return Ok(installed
            .into_iter()
            .filter(|plugin| plugin.source().is_some())
            .collect());
    };
    let plugin: PluginId = selected.parse()?;
    let found = installed
        .into_iter()
        .find(|installed| installed.manifest().id() == &plugin)
        .ok_or_else(|| {
            format!("plugin {plugin} is not installed; run plugin list to see installed plugins")
        })?;
    if found.source().is_none() {
        return Err(format!(
            "plugin {plugin} was installed from a local file; install the new file with plugin install"
        )
        .into());
    }
    Ok(vec![found])
}

#[doc = "Fetches the manifest each target's source serves now, refusing one that names another plugin."]
fn check(plugin: InstalledPlugin) -> CliResult<Checked> {
    let Some(source) = plugin.source() else {
        return Err(format!("plugin {} has no source URL", plugin.manifest().id()).into());
    };
    let remote = source.latest()?;
    if remote.manifest().id() != plugin.manifest().id() {
        return Err(format!(
            "{source} now serves plugin {} instead of {}; nothing was updated",
            remote.manifest().id(),
            plugin.manifest().id()
        )
        .into());
    }
    if remote.manifest().kind() != plugin.manifest().kind() {
        return Err(format!(
            "{source} now serves a {} plugin, but {} is installed as a {} plugin; nothing was updated. Remove it and install the new plugin if you want it",
            remote.manifest().kind(),
            plugin.manifest().id(),
            plugin.manifest().kind()
        )
        .into());
    }
    let signer = Signer::claimed(remote.manifest())?;
    admit_signer(
        plugin.manifest().id(),
        &signer,
        plugin.source(),
        Some(&plugin),
    )?;
    Ok(Checked {
        installed: plugin,
        remote,
        signer,
    })
}

fn check_targets(
    plugins: Vec<InstalledPlugin>,
    single: bool,
) -> CliResult<(Vec<Checked>, Vec<UpdateFailure>)> {
    if single {
        let checked = plugins
            .into_iter()
            .map(check)
            .collect::<CliResult<Vec<_>>>()?;
        return Ok((checked, Vec::new()));
    }
    let mut checked = Vec::with_capacity(plugins.len());
    let mut failures = Vec::new();
    for plugin in plugins {
        let id = plugin.manifest().id().clone();
        let source = plugin.source().map(ToString::to_string);
        match check(plugin) {
            Ok(item) => checked.push(item),
            Err(error) => failures.push(UpdateFailure {
                plugin: id,
                source,
                error: error.to_string(),
            }),
        }
    }
    if checked.is_empty() && !failures.is_empty() {
        let detail = failures
            .iter()
            .map(UpdateFailure::summary)
            .collect::<Vec<_>>()
            .join("; ");
        return Err(detail.into());
    }
    Ok((checked, failures))
}

fn approve_updates(confirm: ConfirmArgs, checked: Vec<Checked>) -> CliResult<Vec<(Checked, bool)>> {
    let summaries: Vec<String> = checked
        .iter()
        .filter(|plugin| plugin.newer())
        .map(Checked::summary)
        .collect();
    if summaries.is_empty() {
        return Ok(checked.into_iter().map(|plugin| (plugin, false)).collect());
    }
    let interactive_multi = summaries.len() > 1
        && !confirm.yes
        && !confirm.dry_run
        && !crate::presentation::json_mode()
        && std::io::stdin().is_terminal();
    if !interactive_multi {
        confirm_removal(
            confirm.into(),
            &format!("updating {}", summaries.join("; ")),
        )?;
        return Ok(checked
            .into_iter()
            .map(|plugin| {
                let newer = plugin.newer();
                (plugin, newer)
            })
            .collect());
    }
    let mut decisions = Vec::with_capacity(checked.len());
    for plugin in checked {
        let approved = if plugin.newer() {
            crate::presentation::prompt_yes(&format!("updating {}", plugin.summary()))?
        } else {
            false
        };
        decisions.push((plugin, approved));
    }
    Ok(decisions)
}

struct AppliedUpdates {
    reports: Vec<Value>,
    applied: Vec<String>,
    planned: Vec<String>,
}

fn apply_decisions(
    decisions: Vec<(Checked, bool)>,
    dry_run: bool,
    single: bool,
    directory: &Path,
    failures: &mut Vec<UpdateFailure>,
) -> CliResult<AppliedUpdates> {
    let mut reports = Vec::with_capacity(decisions.len());
    let mut applied = Vec::new();
    let mut planned = Vec::new();
    for (plugin, approved) in decisions {
        if !approved {
            reports.push(plugin.report(false));
            continue;
        }
        let summary = plugin.summary();
        if dry_run {
            planned.push(summary);
            reports.push(plugin.report(false));
            continue;
        }
        let id = plugin.installed.manifest().id().clone();
        let source = plugin.installed.source().map(ToString::to_string);
        let report_ok = plugin.report(true);
        let report_err = plugin.report(false);
        match plugin
            .remote
            .download()
            .and_then(|package| package.install(directory))
        {
            Ok(_) => {
                applied.push(summary);
                reports.push(report_ok);
            }
            Err(error) if single => return Err(error.into()),
            Err(error) => {
                reports.push(report_err);
                failures.push(UpdateFailure {
                    plugin: id,
                    source,
                    error: error.to_string(),
                });
            }
        }
    }
    Ok(AppliedUpdates {
        reports,
        applied,
        planned,
    })
}

pub(super) fn run(args: &UpdateArgs, directory: &Path) -> CliResult<Output> {
    let single = args.plugin.is_some();
    let (checked, mut failures) = check_targets(targets(args.plugin.as_ref(), directory)?, single)?;
    let decisions = approve_updates(args.confirm, checked)?;
    let outcome = apply_decisions(
        decisions,
        args.confirm.dry_run,
        single,
        directory,
        &mut failures,
    )?;
    let (status, mut message) = if !outcome.planned.is_empty() {
        (
            WriteStatus::DryRun { would_change: true },
            format!("Would update {}", outcome.planned.join("; ")),
        )
    } else if !outcome.applied.is_empty() {
        (
            WriteStatus::Applied,
            format!("Updated {}", outcome.applied.join("; ")),
        )
    } else if !failures.is_empty() {
        let failed = failures
            .iter()
            .map(UpdateFailure::summary)
            .collect::<Vec<_>>()
            .join("; ");
        return Err(failed.into());
    } else {
        (
            WriteStatus::Unchanged,
            "Every plugin installed from a URL is up to date".to_owned(),
        )
    };
    if !failures.is_empty() {
        let failed = failures
            .iter()
            .map(UpdateFailure::summary)
            .collect::<Vec<_>>()
            .join("; ");
        write!(&mut message, "; failed to update: {failed}")?;
    }
    let failure_json: Vec<Value> = failures.iter().map(UpdateFailure::json).collect();
    let mut output = record_output(
        message,
        status.with(json!({
            "schema": "clams.plugin-update.v1",
            "plugins": outcome.reports,
            "failures": failure_json,
        })),
    )?;
    if !failures.is_empty() {
        output.exit_code = 1;
        output.outcome = if outcome.applied.is_empty() && outcome.planned.is_empty() {
            crate::storage::CommandOutcome::Failed
        } else {
            crate::storage::CommandOutcome::Partial
        };
    }
    Ok(output)
}
