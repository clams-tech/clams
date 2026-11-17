#![doc = "`plugin update`: installs newer versions of plugins from the URLs they were installed from, after you approve the origins each new version may contact."]

use std::path::Path;

use clams_engine::plugins::{InstalledPlugin, RemotePlugin, installed_plugins};
use clams_journal::plugin::PluginId;
use serde_json::{Value, json};

use super::{access, admit_signer, license_json, license_text, origins};
use crate::args::plugin::UpdateArgs;
use crate::presentation::confirm_removal;
use crate::storage::{CliResult, Output, record_output};
use crate::write_status::WriteStatus;
use clams_engine::plugins::Signer;

#[doc = "One installed plugin and what its source serves now."]
struct Checked {
    installed: InstalledPlugin,
    remote: RemotePlugin,
    signer: Signer,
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
                Signer::Unsigned => None,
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

pub(super) fn run(args: &UpdateArgs, directory: &Path) -> CliResult<Output> {
    let checked = targets(args.plugin.as_ref(), directory)?
        .into_iter()
        .map(check)
        .collect::<CliResult<Vec<_>>>()?;
    let summaries: Vec<String> = checked
        .iter()
        .filter(|plugin| plugin.newer())
        .map(Checked::summary)
        .collect();
    let (status, message) = if summaries.is_empty() {
        (
            WriteStatus::Unchanged,
            "Every plugin installed from a URL is up to date".to_owned(),
        )
    } else {
        let list = summaries.join("; ");
        confirm_removal(args.confirm, &format!("updating {list}"))?;
        if args.confirm.dry_run {
            (
                WriteStatus::DryRun { would_change: true },
                format!("Would update {list}"),
            )
        } else {
            (WriteStatus::Applied, format!("Updated {list}"))
        }
    };
    let apply = status == WriteStatus::Applied;
    let mut reports = Vec::with_capacity(checked.len());
    for plugin in checked {
        let updating = apply && plugin.newer();
        reports.push(plugin.report(updating));
        if updating {
            plugin.remote.download()?.install(directory)?;
        }
    }
    record_output(
        message,
        status.with(json!({"schema": "clams.plugin-update.v1", "plugins": reports})),
    )
}
