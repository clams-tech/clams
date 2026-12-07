#![doc = "Parsing and validation of `--fiat` currency lists against supported rates and book assets."]

use clams_engine::EngineRead;
use clams_rates::{CurrencyPair, FiatCode};

use crate::storage::CliResult;

#[doc = "Parses optional comma-separated `--fiat` currency codes, deduplicating in order."]
pub(crate) fn parse_optional(raw: &[String]) -> CliResult<Vec<FiatCode>> {
    let mut out = Vec::new();
    for code in raw {
        let parsed = FiatCode::parse(code.trim())?;
        if !out.contains(&parsed) {
            out.push(parsed);
        }
    }
    Ok(out)
}

#[doc = "Parses comma-separated `--fiat` codes, falling back to the book's reporting currency when empty."]
pub(crate) fn parse_or_default(read: &EngineRead<'_>, raw: &[String]) -> CliResult<Vec<FiatCode>> {
    let parsed = parse_optional(raw)?;
    if !parsed.is_empty() {
        validate_fiat_codes(read, &parsed)?;
        return Ok(parsed);
    }
    Ok(vec![crate::setup::reporting_fiat(read, None)?])
}

#[doc = "Parses `--fiat` codes, falling back to the book's reporting currency if configured (or native-only when unset)."]
pub(crate) fn parse_or_configured(
    read: &EngineRead<'_>,
    raw: &[String],
) -> CliResult<Vec<FiatCode>> {
    let parsed = parse_optional(raw)?;
    if !parsed.is_empty() {
        validate_fiat_codes(read, &parsed)?;
        return Ok(parsed);
    }
    let Some(id) = read.root_info()?.reporting_currency else {
        return Ok(Vec::new());
    };
    let Some(record) = read.asset(id)? else {
        return Ok(Vec::new());
    };
    Ok(vec![FiatCode::parse(&record.definition.code)?])
}

fn validate_fiat_codes(read: &EngineRead<'_>, codes: &[FiatCode]) -> CliResult<()> {
    for fiat in codes {
        if clams_rates::SUPPORTED_FIAT_CODES.contains(&fiat.as_str()) {
            continue;
        }
        let pair = CurrencyPair::btc_to(fiat.clone());
        let has_rates = read.rate_coverage(&pair)?.latest.is_some();
        let registered = read.asset_by_code(fiat.as_str())?.is_some();
        if !has_rates && !registered {
            return Err(format!(
                "unsupported fiat currency `{}`; supported rate currencies: {}",
                fiat.as_str(),
                clams_rates::SUPPORTED_FIAT_CODES.join(", ")
            )
            .into());
        }
    }
    Ok(())
}
