#![doc = "Reads and saves book preferences through the existing fiat and native Bitcoin owners."]

use crate::{
    args::settings::{SettingsCommand, SettingsGetArgs, SettingsSetArgs, SettingsUnsetArgs},
    storage::{CliResult, Output, record_output},
    write_status::WriteStatus,
};
use clams_engine::{EngineRead, Settings};
use clams_rates::FiatCode;
use clams_source::proxy::TorProxy;
use serde_json::json;

pub(crate) fn run(command: SettingsCommand) -> CliResult<Output> {
    match command {
        SettingsCommand::Get(SettingsGetArgs {}) => {
            let engine = crate::book::open()?;
            let read = engine.read()?;
            present(&read, &read.settings()?, "clams.settings-get.v1", None)
        }
        SettingsCommand::Set(args) => set(&args),
        SettingsCommand::Unset(args) => unset(&args),
    }
}

fn set(args: &SettingsSetArgs) -> CliResult<Output> {
    let proxy = args.tor_proxy.as_deref().map(TorProxy::parse).transpose()?;
    let mut engine = crate::book::open()?;
    let read = engine.read()?;
    let mut settings = read.settings()?;
    if let Some(method) = args.method {
        settings.method = Some(method.into());
    }
    match args.gains_method {
        Some(method) => {
            let policy = crate::report::gains_policy::build(method, &args.gains, "--gains-method")?;
            settings.gains = Some(match args.effective_from.as_deref() {
                Some(at) => crate::report::gains_policy::dated(
                    settings.gains.take(),
                    at,
                    args.cutover_mode,
                    policy,
                )?,
                None => policy.into(),
            });
        }
        None if args.gains.any() => {
            return Err(
                "gains policy flags are saved only with --gains-method; nothing was changed".into(),
            );
        }
        None => {}
    }
    if let Some(proxy) = proxy {
        settings.tor_proxy = Some(proxy);
    }
    let currency = if let Some(code) = &args.fiat {
        Some(crate::setup::reporting_asset(Some(&read), &FiatCode::parse(code)?)?.0)
    } else if let Some(id) = args.basis_asset {
        Some(read.asset(id)?.ok_or_else(|| format!("basis asset {id} is not registered; list registered assets with clams-cli asset list or select a currency with clams-cli settings set --fiat CODE"))?.definition)
    } else {
        None
    };
    drop(read);
    let written = engine.set_settings(&settings, currency.as_ref())?;
    let read = engine.read()?;
    present(
        &read,
        &read.settings()?,
        "clams.settings-set.v1",
        Some(WriteStatus::committed(written)),
    )
}

fn unset(args: &SettingsUnsetArgs) -> CliResult<Output> {
    if args.currency.fiat || args.currency.basis_asset {
        return Err("the reporting currency has no default, so it cannot be unset; choose another with settings set --fiat CODE or --basis-asset UUID; nothing was changed".into());
    }
    let mut engine = crate::book::open()?;
    let current = engine.read()?.settings()?;
    let mut settings = current.clone();
    if args.preferences.method {
        settings.method = None;
    }
    if args.preferences.tor_proxy {
        settings.tor_proxy = None;
    }
    if args.preferences.gains {
        settings.gains = None;
    }
    crate::presentation::confirm_removal(args.removal, "unsetting saved settings")?;
    let status = if args.removal.dry_run {
        WriteStatus::DryRun {
            would_change: settings != current,
        }
    } else {
        WriteStatus::committed(engine.set_settings(&settings, None)?)
    };
    let read = engine.read()?;
    present(&read, &settings, "clams.settings-unset.v1", Some(status))
}

#[doc = "Presents settings with their effective method; writes pass their status, `settings get` none."]
fn present(
    read: &EngineRead<'_>,
    settings: &Settings,
    schema: &str,
    status: Option<WriteStatus>,
) -> CliResult<Output> {
    let basis = read.root_info()?.reporting_currency;
    let fiat = match basis {
        Some(id) => Some(read.asset(id)?.ok_or_else(|| format!("selected reporting currency {id} is absent; select it with settings set --fiat CODE"))?.definition.code),
        None => None,
    };
    let asset = read.native_bitcoin_asset()?;
    let proxy = settings.tor_proxy.as_ref().map(ToString::to_string);
    let method = settings.effective_method().as_str();
    let saved_method = settings.method.map(clams_lots::SelectionPolicy::as_str);
    let asset_code = match asset {
        Some(id) => Some(
            read.asset(id)?
                .map_or_else(|| id.to_string(), |record| record.definition.code),
        ),
        None => None,
    };
    let fields = [
        ("Fiat", fiat.clone()),
        ("Bitcoin asset", asset_code),
        ("Lot method", Some(method.to_owned())),
        ("Saved lot method", saved_method.map(str::to_owned)),
        (
            "Gains method",
            settings
                .gains
                .as_ref()
                .map(crate::report::gains_policy::schedule_text),
        ),
        ("Tor proxy", proxy.clone()),
    ];
    let mut lines = match status {
        Some(WriteStatus::Unchanged) => vec!["Settings already match; nothing changed".to_owned()],
        Some(WriteStatus::Applied) => vec!["Saved settings".to_owned()],
        Some(WriteStatus::DryRun { .. }) => {
            vec!["Dry run: proposed settings; nothing was written".to_owned()]
        }
        None => Vec::new(),
    };
    lines.push(crate::table::fields(
        &fields
            .iter()
            .map(|(key, value)| {
                vec![
                    (*key).to_owned(),
                    value.as_deref().unwrap_or("unset").to_owned(),
                ]
            })
            .collect::<Vec<_>>(),
    ));
    let value = json!({"schema":schema,"fiat":fiat,"basis_asset":basis.map(|id|id.to_string()),"asset":asset.map(|id|id.to_string()),"method":method,"saved_method":saved_method,"gains_policies":settings.gains.as_ref().map(crate::report::gains_policy::schedule_json),"tor_proxy":proxy});
    record_output(
        lines.join("\n"),
        match status {
            Some(status) => status.with(value),
            None => value,
        },
    )
}
