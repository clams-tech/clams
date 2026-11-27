#![doc = r"Exact valuation policy parameters accepted by asset creation and updates."]

use clams_engine::EngineRead;
use clams_ledger::Decimal;
use clams_storage_sqlite::api::catalogue::ValuationPolicy;

use crate::args::asset::{AssetDetailsArgs, ValuationArg};
use crate::storage::CliResult;

pub(super) fn parse(
    read: &EngineRead<'_>,
    args: &AssetDetailsArgs,
) -> CliResult<Option<ValuationPolicy>> {
    let Some(valuation) = args.valuation else {
        return Ok(None);
    };
    let policy = match valuation {
        ValuationArg::NativeFiat => ValuationPolicy::NativeFiat,
        ValuationArg::RateLookup => ValuationPolicy::RateLookup,
        ValuationArg::Unsupported => ValuationPolicy::Unsupported,
        ValuationArg::FixedQuote => ValuationPolicy::FixedQuote {
            asset: super::resolve_id(
                read,
                args.quote_asset
                    .as_deref()
                    .ok_or("fixed-quote requires --quote-asset and --quote-value")?,
            )?,
            value: exact(args.quote_value.as_deref(), "--quote-value")?,
        },
        ValuationArg::RateAlias => ValuationPolicy::RateAlias {
            base: super::resolve_id(
                read,
                args.base_asset
                    .as_deref()
                    .ok_or("rate-alias requires --base-asset and --ratio")?,
            )?,
            ratio: exact(args.ratio.as_deref(), "--ratio")?,
        },
    };
    require_policy_parameters(args, valuation)?;
    Ok(Some(policy))
}

fn require_policy_parameters(args: &AssetDetailsArgs, policy: ValuationArg) -> CliResult<()> {
    if args.quote_asset.is_some() && !matches!(policy, ValuationArg::FixedQuote) {
        return Err("--quote-asset and --quote-value require --valuation fixed-quote".into());
    }
    if args.base_asset.is_some() && !matches!(policy, ValuationArg::RateAlias) {
        return Err("--base-asset and --ratio require --valuation rate-alias".into());
    }
    Ok(())
}

fn exact(value: Option<&str>, flag: &str) -> CliResult<Decimal> {
    let value = value.ok_or_else(|| format!("pricing policy requires {flag}"))?;
    Ok(Decimal::from_str_exact(value)?)
}
