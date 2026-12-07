#![doc = "Reads and saves book preferences through the existing fiat and native Bitcoin owners."]

use crate::{
    args::{
        report::GainsMethod,
        settings::{SettingsClearArgs, SettingsCommand, SettingsGetArgs, SettingsSetArgs},
    },
    storage::{CliResult, Output, record_output},
    write_status::WriteStatus,
};
use clams_engine::api::catalogue::AssetDefinition;
use clams_engine::{EngineRead, Settings};
use clams_ledger::AssetId;
use clams_lots::{GainsPolicy, SelectionPolicy};
use clams_rates::FiatCode;
use clams_source::proxy::TorProxy;
use serde_json::json;

pub(crate) fn run(command: SettingsCommand) -> CliResult<Output> {
    match command {
        SettingsCommand::Get(SettingsGetArgs {}) => {
            let engine = crate::book::open()?;
            let read = engine.read()?;
            present(
                &read,
                &read.settings()?,
                None,
                "clams.settings-get.v1",
                None,
            )
        }
        SettingsCommand::Set(args) => set(&args),
        SettingsCommand::Clear(args) => clear(&args),
    }
}

fn set(args: &SettingsSetArgs) -> CliResult<Output> {
    let proxy = args.tor_proxy.as_deref().map(TorProxy::parse).transpose()?;
    let parsed_tz = args
        .gains
        .tz
        .as_deref()
        .map(|raw| {
            raw.parse::<clams_ledger::Zone>()
                .map_err(crate::failure::context(
                    "--tz must be UTC, a signed HH:MM fixed offset or an IANA zone name",
                ))
        })
        .transpose()?;
    let mut engine = crate::book::open()?;
    let read = engine.read()?;
    let current = read.settings()?;
    let mut settings = current.clone();
    apply_method_edit(&mut settings, args)?;
    if let Some(proxy) = proxy {
        settings.tor_proxy = Some(proxy);
    }
    if let Some(tz) = parsed_tz {
        settings.timezone = Some(tz);
    }
    let currency = resolve_fiat(&read, args.fiat.as_deref())?;
    let current_basis = read.root_info()?.reporting_currency;
    let currency_changes = currency
        .as_ref()
        .is_some_and(|asset| current_basis != Some(asset.id));
    if args.confirm.dry_run {
        let status = WriteStatus::DryRun {
            would_change: settings != current || currency_changes,
        };
        return present(
            &read,
            &settings,
            currency.as_ref(),
            "clams.settings-set.v1",
            Some(status),
        );
    }
    drop(read);
    let written = engine.set_settings(&settings, currency.as_ref())?;
    let read = engine.read()?;
    present(
        &read,
        &read.settings()?,
        None,
        "clams.settings-set.v1",
        Some(WriteStatus::committed(written)),
    )
}

fn apply_method_edit(settings: &mut Settings, args: &SettingsSetArgs) -> CliResult<()> {
    let Some(method) = args.method else {
        if args.gains.any_non_tz() {
            return Err(
                "gains policy flags are saved only with --method; nothing was changed".into(),
            );
        }
        return Ok(());
    };
    let policy = crate::report::gains_policy::build(method, &args.gains, "--method")?;
    if let Some(at) = args.effective_from.as_deref() {
        let base = settings
            .gains
            .take()
            .or_else(|| settings.method.map(|saved| GainsPolicy::from(saved).into()));
        settings.gains = Some(crate::report::gains_policy::dated(
            base,
            at,
            args.cutover_mode,
            policy,
        )?);
        return Ok(());
    }
    if settings
        .gains
        .as_ref()
        .is_some_and(|schedule| !schedule.later().is_empty())
    {
        crate::presentation::confirm_removal(
            args.confirm.into(),
            "replacing the saved dated cost-method schedule",
        )?;
    }
    match simple_lot_method(method) {
        Some(simple) if !args.gains.any() => {
            settings.method = Some(simple);
            settings.gains = None;
        }
        Some(simple) => {
            settings.method = Some(simple);
            settings.gains = Some(policy.into());
        }
        None => {
            settings.gains = Some(policy.into());
        }
    }
    Ok(())
}

const fn simple_lot_method(method: GainsMethod) -> Option<SelectionPolicy> {
    match method {
        GainsMethod::Fifo => Some(SelectionPolicy::Fifo),
        GainsMethod::Lifo => Some(SelectionPolicy::Lifo),
        GainsMethod::Hifo => Some(SelectionPolicy::Hifo),
        GainsMethod::Lofo => Some(SelectionPolicy::Lofo),
        GainsMethod::AverageCost => Some(SelectionPolicy::AverageCost),
        GainsMethod::SpecificIdentification
        | GainsMethod::PeriodicAverage
        | GainsMethod::PortfolioProportional
        | GainsMethod::TaxOptimized => None,
    }
}

fn resolve_fiat(
    read: &EngineRead<'_>,
    selector: Option<&str>,
) -> CliResult<Option<AssetDefinition>> {
    let Some(selector) = selector else {
        return Ok(None);
    };
    if let Ok(id) = selector.parse::<AssetId>() {
        let record = read.asset(id)?.ok_or_else(|| {
            format!(
                "fiat asset {id} is not registered; list registered assets with clams asset list or select a currency with clams settings set --fiat CODE"
            )
        })?;
        return Ok(Some(record.definition));
    }
    Ok(Some(
        crate::setup::reporting_asset(Some(read), &FiatCode::parse(selector)?)?.0,
    ))
}

fn clear(args: &SettingsClearArgs) -> CliResult<Output> {
    let mut engine = crate::book::open()?;
    let current = engine.read()?.settings()?;
    let mut settings = current.clone();
    if args.method {
        settings.method = None;
        settings.gains = None;
    }
    if args.tor_proxy {
        settings.tor_proxy = None;
    }
    if args.tz {
        settings.timezone = None;
    }
    crate::presentation::confirm_removal(args.removal, "clearing saved settings")?;
    let status = if args.removal.dry_run {
        WriteStatus::DryRun {
            would_change: settings != current,
        }
    } else {
        WriteStatus::committed(engine.set_settings(&settings, None)?)
    };
    let read = engine.read()?;
    present(
        &read,
        &settings,
        None,
        "clams.settings-clear.v1",
        Some(status),
    )
}

#[doc = "Presents settings with their effective method; writes pass their status, `settings get` none."]
fn present(
    read: &EngineRead<'_>,
    settings: &Settings,
    proposed_currency: Option<&AssetDefinition>,
    schema: &str,
    status: Option<WriteStatus>,
) -> CliResult<Output> {
    let (basis, fiat) = if let Some(definition) = proposed_currency {
        (Some(definition.id), Some(definition.code.clone()))
    } else {
        let basis = read.root_info()?.reporting_currency;
        let fiat = match basis {
            Some(id) => Some(read.asset(id)?.ok_or_else(|| format!("selected reporting currency {id} is absent; select it with settings set --fiat CODE"))?.definition.code),
            None => None,
        };
        (basis, fiat)
    };
    let asset = read.native_bitcoin_asset()?;
    let proxy = settings.tor_proxy.as_ref().map(ToString::to_string);
    let timezone = settings.effective_timezone().to_string();
    let saved_timezone = settings.timezone.as_ref().map(ToString::to_string);
    let method = settings.effective_method().as_str();
    let saved_method = settings.method.map(SelectionPolicy::as_str);
    let asset_code = match asset {
        Some(id) => Some(
            read.asset(id)?
                .map_or_else(|| id.to_string(), |record| record.definition.code),
        ),
        None => None,
    };
    let fields = [
        ("Fiat", fiat.clone()),
        ("Timezone", Some(timezone.clone())),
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
    let value = json!({"schema":schema,"fiat":fiat,"timezone":timezone,"saved_timezone":saved_timezone,"basis_asset":basis.map(|id|id.to_string()),"asset":asset.map(|id|id.to_string()),"method":method,"saved_method":saved_method,"gains_policies":settings.gains.as_ref().map(crate::report::gains_policy::schedule_json),"tor_proxy":proxy});
    record_output(
        lines.join("\n"),
        match status {
            Some(status) => status.with(value),
            None => value,
        },
    )
}
