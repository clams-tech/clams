#![doc = r"Asset argument conversion and partial edits of common catalogue metadata."]

use clams_engine::EngineRead;
use clams_ledger::{AssetId, Uuid};
use clams_storage_sqlite::api::catalogue::{
    AssetClass, AssetDefinition, AssetIssuer, AssetReference,
};

use crate::args::asset::{
    AddAssetArgs, AssetClassArg, AssetDetailsArgs, ClearAssetDetailsArgs, UpdateAssetArgs,
};
use crate::storage::CliResult;

pub(super) fn new(read: &EngineRead<'_>, args: &AddAssetArgs) -> CliResult<AssetDefinition> {
    let precision = match (args.precision, args.class) {
        (Some(precision), _) => precision,
        (None, AssetClassArg::Fiat) => 2,
        (None, _) => {
            return Err(
                "--precision is required unless --class fiat is selected (which defaults to 2)"
                    .into(),
            );
        }
    };
    let default_valuation = if matches!(args.class, AssetClassArg::Fiat) {
        clams_storage_sqlite::api::catalogue::ValuationPolicy::NativeFiat
    } else {
        clams_storage_sqlite::api::catalogue::ValuationPolicy::Unsupported
    };
    let definition = AssetDefinition {
        id: AssetId::try_from(Uuid::new_v4())?,
        code: args.code.clone(),
        label: args.label.clone().unwrap_or_else(|| args.code.clone()),
        class: args.class.into(),
        unit: args.unit.as_deref().unwrap_or(&args.code).parse()?,
        precision,
        display_precision: args.display_precision.unwrap_or(precision),
        valuation_policy: super::valuation::parse(read, &args.details)?
            .unwrap_or(default_valuation),
        issuer: issuer(&args.details)?,
        reference: reference(&args.details)?,
        aliases: aliases(&args.details)?,
    };
    definition.validate()?;
    Ok(definition)
}

pub(super) fn updated(
    read: &EngineRead<'_>,
    current: &AssetDefinition,
    args: &UpdateAssetArgs,
) -> CliResult<AssetDefinition> {
    let mut definition = current.clone();
    if let Some(code) = &args.code {
        definition.code.clone_from(code);
    }
    if let Some(label) = &args.label {
        definition.label.clone_from(label);
    }
    if let Some(class) = args.class {
        definition.class = class.into();
    }
    if let Some(unit) = &args.unit {
        definition.unit = unit.parse()?;
    }
    if let Some(precision) = args.precision {
        definition.precision = precision;
    }
    if let Some(precision) = args.display_precision {
        definition.display_precision = precision;
    }
    apply_details(read, &mut definition, &args.details, &args.clear)?;
    definition.validate()?;
    Ok(definition)
}

fn apply_details(
    read: &EngineRead<'_>,
    definition: &mut AssetDefinition,
    args: &AssetDetailsArgs,
    clear: &ClearAssetDetailsArgs,
) -> CliResult<()> {
    if let Some(policy) = super::valuation::parse(read, args)? {
        definition.valuation_policy = policy;
    }
    if args.issuer_code.is_some() || clear.clear_issuer {
        definition.issuer = issuer(args)?;
    }
    if args.reference.is_some() || clear.clear_reference {
        definition.reference = reference(args)?;
    }
    if !args.alias.is_empty() || clear.clear_aliases {
        definition.aliases = aliases(args)?;
    }
    Ok(())
}

fn issuer(args: &AssetDetailsArgs) -> CliResult<Option<AssetIssuer>> {
    match (&args.issuer_code, &args.issuer_name) {
        (Some(code), Some(name)) => Ok(Some(AssetIssuer {
            code: code.clone(),
            name: name.clone(),
        })),
        (None, None) => Ok(None),
        _ => Err("issuer metadata requires both --issuer-code and --issuer-name".into()),
    }
}

fn reference(args: &AssetDetailsArgs) -> CliResult<Option<AssetReference>> {
    args.reference.as_deref().map(parse_reference).transpose()
}

fn parse_reference(value: &str) -> CliResult<AssetReference> {
    crate::config::decode(value.as_bytes(), "asset reference", &["asset", "add"], None)
}

fn aliases(args: &AssetDetailsArgs) -> CliResult<Vec<AssetReference>> {
    let mut aliases = args
        .alias
        .iter()
        .map(|value| parse_reference(value))
        .collect::<Result<Vec<AssetReference>, _>>()?;
    aliases.sort();
    Ok(aliases)
}

impl From<AssetClassArg> for AssetClass {
    fn from(value: AssetClassArg) -> Self {
        match value {
            AssetClassArg::Bitcoin => Self::Bitcoin,
            AssetClassArg::Fiat => Self::Fiat,
            AssetClassArg::Stablecoin => Self::Stablecoin,
            AssetClassArg::Commodity => Self::Commodity,
            AssetClassArg::Equity => Self::Equity,
            AssetClassArg::Bond => Self::Bond,
            AssetClassArg::Other => Self::Other,
        }
    }
}
