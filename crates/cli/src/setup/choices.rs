#![doc = "Resolves setup fiat and Bitcoin source choices without changing the book."]

use clams_engine::EngineRead;
use clams_ledger::{AssetId, OnchainSourceId, Uuid};
use clams_rates::FiatCode;
use clams_storage_sqlite::api::MAX_PAGE_ROWS;
use clams_storage_sqlite::api::catalogue::{
    AssetClass, AssetDefinition, AssetReference, OnchainChain, OnchainSourceDefinition,
    ValuationPolicy,
};

use crate::{args::setup::SetupArgs, onchain, storage::CliResult};

pub(super) fn fiat(
    args: &SetupArgs,
    read: Option<&EngineRead<'_>>,
    interactive: bool,
) -> CliResult<FiatCode> {
    if let Some(code) = &args.fiat {
        return Ok(FiatCode::parse(code)?);
    }
    if let Some(read) = read
        && read.root_info()?.reporting_currency.is_some()
    {
        return crate::setup::reporting_fiat(read, None);
    }
    let code = super::prompt::required(
        "Reporting fiat currency (for example AUD, USD or EUR)",
        "--fiat CODE",
        interactive,
    )?;
    Ok(FiatCode::parse(&code)?)
}

pub(crate) fn asset(
    read: Option<&EngineRead<'_>>,
    fiat: &FiatCode,
) -> CliResult<(AssetDefinition, bool)> {
    let code = fiat.as_str();
    if let Some(record) = read
        .map(|read| read.asset_by_code(code))
        .transpose()?
        .flatten()
    {
        if !record.definition.is_reporting_fiat() {
            return Err(format!("asset {code} is not a native fiat reporting asset in currency units at precision 2; inspect it with asset get --asset {code} and correct it with asset update").into());
        }
        return Ok((record.definition, false));
    }
    let reference = AssetReference::Fiat {
        code: code.to_owned(),
    };
    if let Some(owner) = read
        .map(|read| read.asset_by_reference(&reference))
        .transpose()?
        .flatten()
    {
        return Err(format!("fiat {code} is already registered as asset {} with code {}; correct its code with asset update before setup", owner.definition.id, owner.definition.code).into());
    }
    let definition = AssetDefinition {
        id: AssetId::try_from(Uuid::new_v4())?,
        code: code.to_owned(),
        label: code.to_owned(),
        class: AssetClass::Fiat,
        unit: code.parse()?,
        precision: 2,
        display_precision: 2,
        valuation_policy: ValuationPolicy::NativeFiat,
        issuer: None,
        reference: Some(reference),
        aliases: Vec::new(),
    };
    definition.validate()?;
    Ok((definition, true))
}

#[doc = "The saved bitcoin-chain onchain sources; liquid sources do not serve Bitcoin wallets."]
pub(super) fn sources(read: Option<&EngineRead<'_>>) -> CliResult<Vec<OnchainSourceDefinition>> {
    let Some(read) = read else {
        return Ok(Vec::new());
    };
    let mut cursor = None;
    let mut result = Vec::new();
    loop {
        let page =
            read.onchain_sources(cursor.as_ref(), crate::storage::page_limit(MAX_PAGE_ROWS)?)?;
        result.extend(
            page.items
                .into_iter()
                .map(|record| record.definition)
                .filter(|definition| definition.chain == OnchainChain::Bitcoin),
        );
        cursor = page.next;
        if cursor.is_none() {
            return Ok(result);
        }
    }
}

pub(super) fn source(
    saved: &[OnchainSourceDefinition],
    interactive: bool,
) -> CliResult<Option<OnchainSourceDefinition>> {
    if !saved.is_empty() {
        return Ok(None);
    }
    if !interactive {
        return Err("setup needs a Bitcoin onchain source; register one with onchain add --chain bitcoin and rerun setup, or run setup in a terminal without --json or --no-input to be asked; see setup --help".into());
    }
    let kind = super::prompt::required(
        "Bitcoin source kind (electrum, bitcoin-rpc or esplora)",
        "a Bitcoin source kind",
        interactive,
    )?;
    let label = super::prompt::required(
        "Bitcoin source label",
        "a Bitcoin source label",
        interactive,
    )?;
    let url = super::prompt::required("Bitcoin source URL", "a Bitcoin source URL", interactive)?;
    let cookie = if onchain::normalize_kind(&kind) == "bitcoinrpc" {
        Some(super::prompt::required(
            "Bitcoin Core cookie-file path (not its contents)",
            "a Bitcoin Core cookie-file path",
            interactive,
        )?)
    } else {
        None
    };
    let definition = onchain::definition(
        OnchainSourceId::try_from(Uuid::new_v4())?,
        OnchainChain::Bitcoin,
        &kind,
        &label,
        &url,
        None,
        cookie.as_deref(),
    )?;
    Ok(Some(definition))
}
