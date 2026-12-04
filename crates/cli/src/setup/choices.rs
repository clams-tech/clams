#![doc = "Resolves setup fiat and Bitcoin source choices without changing the book."]

use clams_engine::{
    EngineRead,
    api::{
        MAX_PAGE_ROWS,
        catalogue::{
            AssetDefinition, AssetReference, OnchainChain, OnchainSourceDefinition,
            OnchainSourceKind,
        },
    },
};
use clams_ledger::{AssetId, OnchainSourceId};
use clams_rates::{FiatCode, SUPPORTED_FIAT_CODES};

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
    let code = super::prompt::chosen(
        "Reporting fiat currency",
        &SUPPORTED_FIAT_CODES,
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
            return Err(format!("asset {code} is not a native fiat reporting asset in currency units at precision 2; inspect it with asset get {code} and correct it with asset update").into());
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
    let definition = AssetDefinition::reporting_fiat(
        AssetId::try_from(uuid::Uuid::new_v4().into_bytes())?,
        code,
    )?;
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

#[doc = "The Bitcoin source setup must add: none when the requested or any saved source suffices."]
pub(super) fn source(
    args: &SetupArgs,
    saved: &[OnchainSourceDefinition],
    interactive: bool,
) -> CliResult<Option<OnchainSourceDefinition>> {
    let requested = args.onchain_kind.is_some()
        || args.onchain_label.is_some()
        || args.onchain_url.is_some()
        || args.onchain_cookie.is_some();
    if !requested && !saved.is_empty() {
        return Ok(None);
    }
    if !requested && !interactive {
        return Err("setup needs a Bitcoin onchain source; pass --onchain-kind, --onchain-label and --onchain-url (and --onchain-cookie for bitcoin-rpc), or run setup in a terminal without --json or --no-input to be asked; see setup --help".into());
    }
    let definition = requested_source(args, interactive)?;
    let Some(existing) = saved.iter().find(|source| source.label == definition.label) else {
        return Ok(Some(definition));
    };
    if existing.settings != definition.settings {
        return Err(format!("Bitcoin source \"{}\" is already saved with other settings; change it with onchain update {}, or pass another --onchain-label", existing.label, existing.id).into());
    }
    Ok(None)
}

fn requested_source(args: &SetupArgs, interactive: bool) -> CliResult<OnchainSourceDefinition> {
    let kinds = OnchainSourceKind::ALL.map(OnchainSourceKind::as_str);
    let kind = if let Some(kind) = args.onchain_kind {
        OnchainSourceKind::from(kind)
    } else {
        let chosen = super::prompt::chosen(
            "Bitcoin source kind",
            &kinds,
            "--onchain-kind KIND",
            interactive,
        )?;
        OnchainSourceKind::ALL
            .into_iter()
            .find(|candidate| candidate.as_str() == chosen)
            .ok_or_else(|| format!("unsupported onchain kind: {chosen}"))?
    };
    let url = super::prompt::given_or_required(
        args.onchain_url.as_deref(),
        "Bitcoin source URL",
        "--onchain-url URL",
        interactive,
    )?;
    let label = match args.onchain_label.as_deref() {
        Some(label) => label.to_owned(),
        None if args.onchain_kind.is_some() && args.onchain_url.is_some() => {
            default_onchain_label(kind).to_owned()
        }
        None => {
            super::prompt::required("Bitcoin source label", "--onchain-label LABEL", interactive)?
        }
    };
    let cookie = if kind == OnchainSourceKind::BitcoinRpc {
        Some(super::prompt::given_or_required(
            args.onchain_cookie.as_deref(),
            "Bitcoin Core cookie-file path (not its contents)",
            "--onchain-cookie PATH",
            interactive,
        )?)
    } else if args.onchain_cookie.is_some() {
        return Err("--onchain-cookie applies only to bitcoin-rpc sources; remove it or pass --onchain-kind bitcoin-rpc".into());
    } else {
        None
    };
    onchain::definition(
        OnchainSourceId::try_from(uuid::Uuid::new_v4().into_bytes())?,
        OnchainChain::Bitcoin,
        kind,
        &label,
        &url,
        None,
        cookie.as_deref(),
    )
}

const fn default_onchain_label(kind: OnchainSourceKind) -> &'static str {
    match kind {
        OnchainSourceKind::Electrum => "Bitcoin Electrum",
        OnchainSourceKind::BitcoinRpc => "Bitcoin Core RPC",
        OnchainSourceKind::Esplora => "Bitcoin Esplora",
        _ => "Onchain source",
    }
}
