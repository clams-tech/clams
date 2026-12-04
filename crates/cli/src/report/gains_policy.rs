#![doc = "Builds realized-gains policies from command flags and presents them, with their effective instants, as text and JSON."]

use clams_engine::Settings;
use clams_ledger::Timestamp;
use clams_lots::{
    AveragePeriod, CostMethod, Cutover, CutoverMode, FeePolicy, GainsPolicy, HoldingPeriod,
    LongTermTax, LossDeferral, MatchingRule, PolicySchedule, ReplacementHeld, SelectionPolicy,
    SelectionScope, Threshold,
};
use serde_json::{Value, json};

use crate::args::report::{
    CutoverModeArg, FeePolicyArg, GainsMethod, GainsPolicyArgs, HeldArg, HoldingArg,
    LongTermTaxArg, PeriodArg, ScopeArg,
};
use crate::storage::CliResult;

#[doc = "Validates one policy from `method` and the building-block flags; omitted blocks use their defaults."]
pub(crate) fn build(
    method: GainsMethod,
    args: &GainsPolicyArgs,
    method_flag: &str,
) -> CliResult<GainsPolicy> {
    let method = cost_method(method, args, method_flag)?;
    let deferral = deferral(args)?;
    let matching = args
        .matching
        .iter()
        .map(|rule| {
            rule.replace('-', "_").parse::<MatchingRule>().map_err(|error| {
                format!("--match {rule} is invalid: {error}; use same-day, days-after:N or days-before:N").into()
            })
        })
        .collect::<CliResult<Vec<_>>>()?;
    let time_zone = super::history::timezone(args.tz.as_deref().unwrap_or("UTC"))?;
    let scope = match args.scope {
        None | Some(ScopeArg::Pool) => SelectionScope::Pool,
        Some(ScopeArg::Custody) => SelectionScope::Custody,
    };
    let policy = GainsPolicy::try_new(method, scope, matching, deferral, time_zone)?;
    match args.fee_policy {
        Some(FeePolicyArg::SeparateDisposal) => {
            Ok(policy.with_fee_policy(FeePolicy::SeparateDisposal)?)
        }
        Some(FeePolicyArg::NonCession) => Ok(policy.with_fee_policy(FeePolicy::NonCession)?),
        None => Ok(policy),
    }
}

#[doc = "The policies a report runs with: one built from `method` and the building-block flags for"]
#[doc = "the whole history when any is given, a building block alone taking the saved lot method or"]
#[doc = "fifo; otherwise the saved dated policies."]
pub(crate) fn effective(
    settings: &Settings,
    method: Option<GainsMethod>,
    args: &GainsPolicyArgs,
) -> CliResult<PolicySchedule> {
    if method.is_none() && !args.any() {
        return Ok(settings.effective_gains());
    }
    let method = method.unwrap_or_else(|| lot_method(settings.effective_method()));
    Ok(build(method, args, "--method")?.into())
}

#[doc = "The saved policies with `policy` taking effect at the RFC 3339 instant `effective_from`,"]
#[doc = "replacing a saved policy that takes effect at the same instant."]
pub(crate) fn dated(
    saved: Option<PolicySchedule>,
    effective_from: &str,
    cutover_mode: Option<CutoverModeArg>,
    policy: GainsPolicy,
) -> CliResult<PolicySchedule> {
    let at = crate::time_input::parse_instant(
        "--effective-from",
        effective_from,
        Some(policy.time_zone()),
    )?;
    let saved = saved.ok_or(
        "--effective-from adds a policy after the saved one, and no gains policy is saved; save the policy that applies from the beginning with settings set --method without --effective-from first; nothing was changed",
    )?;
    let mode = match cutover_mode {
        None | Some(CutoverModeArg::CarryOver) => CutoverMode::CarryOver,
        Some(CutoverModeArg::Segregate) => CutoverMode::Segregate,
    };
    let (first, mut later) = saved.into_parts();
    later.retain(|cutover| cutover.at() != at);
    let position = later
        .iter()
        .position(|cutover| cutover.at() > at)
        .unwrap_or(later.len());
    later.insert(position, Cutover::new(at, policy).with_mode(mode));
    Ok(PolicySchedule::try_new(first, later)?)
}

#[doc = "The command method that names a lot selection order."]
const fn lot_method(policy: SelectionPolicy) -> GainsMethod {
    match policy {
        SelectionPolicy::Lifo => GainsMethod::Lifo,
        SelectionPolicy::Hifo => GainsMethod::Hifo,
        SelectionPolicy::Lofo => GainsMethod::Lofo,
        SelectionPolicy::AverageCost => GainsMethod::AverageCost,
        SelectionPolicy::Fifo | _ => GainsMethod::Fifo,
    }
}

fn validate_method_flags(
    method: GainsMethod,
    args: &GainsPolicyArgs,
    method_flag: &str,
) -> CliResult<()> {
    if args.undesignated.is_some() && !matches!(method, GainsMethod::SpecificIdentification) {
        return Err(format!(
            "--undesignated applies only to {method_flag} specific-identification"
        )
        .into());
    }
    if args.period.is_some() && !matches!(method, GainsMethod::PeriodicAverage) {
        return Err(format!("--period applies only to {method_flag} periodic-average").into());
    }
    if args.long_term_tax.is_some() && !matches!(method, GainsMethod::TaxOptimized) {
        return Err(format!("--long-term-tax applies only to {method_flag} tax-optimized").into());
    }
    Ok(())
}

fn cost_method(
    method: GainsMethod,
    args: &GainsPolicyArgs,
    method_flag: &str,
) -> CliResult<CostMethod> {
    validate_method_flags(method, args, method_flag)?;
    let long_term = long_term(method, args, method_flag)?;
    Ok(match method {
        GainsMethod::Fifo => CostMethod::Select(SelectionPolicy::Fifo),
        GainsMethod::Lifo => CostMethod::Select(SelectionPolicy::Lifo),
        GainsMethod::Hifo => CostMethod::Select(SelectionPolicy::Hifo),
        GainsMethod::Lofo => CostMethod::Select(SelectionPolicy::Lofo),
        GainsMethod::AverageCost => CostMethod::Select(SelectionPolicy::AverageCost),
        GainsMethod::SpecificIdentification => CostMethod::SpecificIdentification {
            undesignated: args.undesignated.map_or(SelectionPolicy::Fifo, Into::into),
        },
        GainsMethod::PeriodicAverage => CostMethod::PeriodicAverage(match args.period {
            None | Some(PeriodArg::Year) => AveragePeriod::Year,
            Some(PeriodArg::Month) => AveragePeriod::Month,
        }),
        GainsMethod::PortfolioProportional => CostMethod::PortfolioProportional,
        GainsMethod::TaxOptimized => CostMethod::TaxOptimized {
            long_term: long_term.ok_or_else(|| format!("{method_flag} tax-optimized needs --long-term, such as --long-term more-than:1y"))?,
            long_term_tax: match args.long_term_tax {
                None | Some(LongTermTaxArg::ReducedRate) => LongTermTax::ReducedRate,
                Some(LongTermTaxArg::Exempt) => LongTermTax::Exempt,
            },
        },
    })
}

#[doc = "The validated --long-term threshold, which only tax-optimized takes."]
fn long_term(
    method: GainsMethod,
    args: &GainsPolicyArgs,
    method_flag: &str,
) -> CliResult<Option<Threshold>> {
    Ok(match (&args.long_term, method) {
        (Some(text), GainsMethod::TaxOptimized) => Some(
            text.parse::<Threshold>()
                .map_err(|error| format!("--long-term {text} is invalid: {error}"))?,
        ),
        (Some(_), _) => {
            return Err(format!("--long-term applies only to {method_flag} tax-optimized").into());
        }
        (None, _) => None,
    })
}

fn deferral(args: &GainsPolicyArgs) -> CliResult<Option<LossDeferral>> {
    let Some(window) = &args.loss_deferral else {
        if args.replacement_held.is_some() || args.holding_period.is_some() {
            return Err(
                "--replacement-held and --holding-period apply only with --loss-deferral".into(),
            );
        }
        return Ok(None);
    };
    let invalid =
        || format!("--loss-deferral {window} must be BEFORE:AFTER whole days, such as 30:30");
    let (before, after) = window.split_once(':').ok_or_else(invalid)?;
    let days = |text: &str| {
        text.parse::<u16>()
            .map_err(|error| format!("{}: {error}", invalid()))
    };
    let held = match args.replacement_held {
        None | Some(HeldArg::Acquired) => ReplacementHeld::Acquired,
        Some(HeldArg::WindowEnd) => ReplacementHeld::WindowEnd,
    };
    let holding = match args.holding_period {
        None | Some(HoldingArg::Own) => HoldingPeriod::Own,
        Some(HoldingArg::Inherited) => HoldingPeriod::Inherited,
    };
    Ok(Some(LossDeferral::try_new(
        days(before)?,
        days(after)?,
        held,
        holding,
    )?))
}

#[doc = "Each policy in time order with `effective_from`, null for the first, which applies from the"]
#[doc = "beginning."]
pub(crate) fn schedule_json(schedule: &PolicySchedule) -> Value {
    let first = policy_json(None, None, schedule.first());
    let later = schedule
        .later()
        .iter()
        .map(|cutover| policy_json(Some(cutover.at()), Some(cutover.mode()), cutover.policy()));
    Value::Array(std::iter::once(first).chain(later).collect())
}

#[doc = "The cost methods in time order, each later one with the instant it takes effect."]
pub(crate) fn schedule_text(schedule: &PolicySchedule) -> String {
    std::iter::once(schedule.first().method().as_str().to_owned())
        .chain(schedule.later().iter().map(|cutover| {
            format!(
                "{} from {}",
                cutover.policy().method().as_str(),
                cutover.at().to_rfc3339()
            )
        }))
        .collect::<Vec<_>>()
        .join(", then ")
}

#[doc = "Every building block of a policy, with absent blocks as null."]
fn policy_json(
    effective_from: Option<Timestamp>,
    cutover_mode: Option<CutoverMode>,
    policy: &GainsPolicy,
) -> Value {
    let method = policy.method();
    json!({
        "effective_from": effective_from.map(clams_ledger::Timestamp::to_rfc3339),
        "cutover_mode": cutover_mode.map(CutoverMode::as_str),
        "method": method.as_str(),
        "undesignated": match method {
            CostMethod::SpecificIdentification { undesignated } => Some(undesignated.as_str()),
            CostMethod::Select(_)
            | CostMethod::PeriodicAverage(_)
            | CostMethod::PortfolioProportional
            | CostMethod::TaxOptimized { .. }
            | _ => None,
        },
        "period": match method {
            CostMethod::PeriodicAverage(period) => Some(period.as_str()),
            CostMethod::Select(_)
            | CostMethod::SpecificIdentification { .. }
            | CostMethod::PortfolioProportional
            | CostMethod::TaxOptimized { .. }
            | _ => None,
        },
        "long_term": match method {
            CostMethod::TaxOptimized { long_term, .. } => Some(long_term.to_string()),
            CostMethod::Select(_)
            | CostMethod::SpecificIdentification { .. }
            | CostMethod::PeriodicAverage(_)
            | CostMethod::PortfolioProportional
            | _ => None,
        },
        "long_term_tax": match method {
            CostMethod::TaxOptimized { long_term_tax, .. } => Some(long_term_tax.as_str()),
            CostMethod::Select(_)
            | CostMethod::SpecificIdentification { .. }
            | CostMethod::PeriodicAverage(_)
            | CostMethod::PortfolioProportional
            | _ => None,
        },
        "fee_policy": policy.fee_policy().as_str(),
        "scope": policy.scope().as_str(),
        "matching": policy.matching().iter().map(|rule| rule.as_text()).collect::<Vec<_>>(),
        "loss_deferral": policy.deferral().map(|deferral| json!({
            "days_before": deferral.days_before(),
            "days_after": deferral.days_after(),
            "replacement_held": deferral.held().as_str(),
            "holding_period": deferral.holding_period().as_str(),
        })),
        "time_zone": policy.time_zone().to_string(),
    })
}
