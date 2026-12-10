#![doc = "Checks for and installs signed Clams CLI releases from GitHub Releases."]

use clams_engine::CancellationToken;
use clams_engine::update::{
    ReleaseTarget, ReleaseVersion, UpdateKind, UpdatePlan, UpdateRequest, UpdateSelection,
    apply_update, current_install_path, plan_update,
};
use serde_json::{Value, json};

use crate::args::update::{UpdateArgs, release_key, release_source};
use crate::presentation::confirm_removal;
use crate::storage::{CliResult, Output, record_output};
use crate::write_status::WriteStatus;

pub(crate) fn run(args: &UpdateArgs, cancellation: &CancellationToken) -> CliResult<Output> {
    let source = release_source()?;
    let signer = release_key()?;
    let current = ReleaseVersion::parse(env!("CARGO_PKG_VERSION"))?;
    let target = ReleaseTarget::current()?;
    let install_path = current_install_path()?;
    let selection = match &args.target {
        Some(version) => UpdateSelection::Exact(version.clone()),
        None => UpdateSelection::Latest,
    };
    let request = UpdateRequest::new(source, signer, selection, current, target, install_path);
    let plan = plan_update(&request, cancellation)?;
    if !plan.would_change() {
        let (status, message) = if args.confirm.dry_run {
            (
                WriteStatus::DryRun {
                    would_change: false,
                },
                format!(
                    "Already on clams {}; nothing would change",
                    plan.current_version()
                ),
            )
        } else {
            (
                WriteStatus::Unchanged,
                format!("Already on clams {}", plan.current_version()),
            )
        };
        return record_output(message, payload(status, &plan));
    }
    let detail = describe_change(&plan);
    let (gerund, infinitive, past) = match plan.kind() {
        UpdateKind::Downgrade => ("downgrading", "downgrade", "Downgraded"),
        UpdateKind::Upgrade | UpdateKind::UpToDate | _ => ("updating", "update", "Updated"),
    };
    confirm_removal(args.confirm.into(), &format!("{gerund} {detail}"))?;
    let (status, message) = if args.confirm.dry_run {
        (
            WriteStatus::DryRun { would_change: true },
            format!("Would {infinitive} {detail}"),
        )
    } else {
        apply_update(&plan, cancellation)?;
        (WriteStatus::Applied, format!("{past} {detail}"))
    };
    record_output(message, payload(status, &plan))
}

fn describe_change(plan: &UpdatePlan) -> String {
    format!(
        "clams {} to {} ({}, signed by {}) at {}",
        plan.current_version(),
        plan.target_version(),
        plan.tag(),
        plan.signer(),
        plan.install_path().display()
    )
}

fn payload(status: WriteStatus, plan: &UpdatePlan) -> Value {
    status.with(json!({
        "schema": "clams.update.v1",
        "current_version": plan.current_version().to_string(),
        "target_version": plan.target_version().to_string(),
        "tag": plan.tag(),
        "target": plan.target().as_str(),
        "artifact": plan.artifact(),
        "sha256": plan.sha256(),
        "install_path": plan.install_path().display().to_string(),
        "release_url": plan.release_url(),
        "signer": plan.signer().as_str(),
    }))
}
