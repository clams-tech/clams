#![doc = "Wallet connection settings normalization into members and definitions."]

mod validation;
use validation::{definition_limits, reject_overlapping_ranges, validate_definition_inputs};

use super::types::{BitcoinXpubShape, WalletConnectionError};
use crate::connections::ConnectionDescriptor;
use crate::connections::{ConfigurationRejection, reject};
use bitcoin::bip32::{DerivationPath, Fingerprint};
use clams_bitcoin_wallet::{
    definition::{
        NetworkKind, ParsedXpub, ScriptType, WalletDefinition, WalletMember, XpubSpec,
        XpubWildcard as CoreWildcard,
    },
    discovery::{DiscoveryTarget, GapLimit},
};
use clams_ledger::OnchainSourceId;
use clams_storage_sqlite::api::catalogue::{
    BitcoinDescriptorConnectionConfiguration, BitcoinXpubConnectionConfiguration,
    ConfigurationReason, ConfigurationRule, ConnectionConfiguration, ConnectionConfigurationRecord,
    ConnectionSettings, FieldProblem, MAX_WALLET_MEMBERS, WalletDiscoveryPolicy,
    WalletDiscoveryTarget, WalletScriptType, XpubOrigin, XpubWalletDefinition, XpubWildcard,
};
use clams_storage_sqlite::api::{ConnectionKind, ConnectionRecord, ConnectionState};
use std::{collections::BTreeSet, str::FromStr};

pub(super) struct NormalizedWallet {
    pub settings: ConnectionSettings,
    pub network: bitcoin::Network,
    pub source_id: OnchainSourceId,
    pub members: Vec<NormalizedMember>,
}

pub(super) struct NormalizedMember {
    pub member: WalletMember,
    pub target: WalletDiscoveryTarget,
    pub discovery_target: DiscoveryTarget,
}

#[doc = "Reads the network and discovery properties of a bounded public Bitcoin descriptor."]
#[doc = "# Errors"]
#[doc = "Rejects malformed descriptors and private keys without disclosing their contents."]
pub fn inspect_bitcoin_descriptor(
    encoded: &str,
) -> Result<clams_bitcoin_wallet::definition::DescriptorShape, WalletConnectionError> {
    clams_bitcoin_wallet::definition::DescriptorShape::parse(encoded, definition_limits()?)
        .map_err(ConfigurationRejection::caused(format(
            "definitions.descriptor",
            "a public Bitcoin output descriptor",
        )))
        .map_err(Into::into)
}

#[doc = "Reads the network class and implied script type of a BIP-32 or SLIP-132 extended public key."]
#[doc = "# Errors"]
#[doc = "Rejects malformed keys and private extended keys without disclosing their contents."]
pub fn inspect_bitcoin_xpub(encoded: &str) -> Result<BitcoinXpubShape, WalletConnectionError> {
    let parsed = parse_xpub(encoded)?;
    Ok(BitcoinXpubShape {
        mainnet_key: parsed.network() == NetworkKind::Main,
        implied_script_type: parsed.implied_script_type().and_then(wallet_script_type),
    })
}

pub(crate) fn wallet_bip329_origin(
    settings: &ConnectionSettings,
) -> Result<Option<String>, clams_storage_sqlite::api::StorageError> {
    if !matches!(
        settings,
        ConnectionSettings::BitcoinXpub(_) | ConnectionSettings::BitcoinDescriptor(_)
    ) {
        return Ok(None);
    }
    let normalized = normalize_settings(settings).map_err(|error| {
        clams_storage_sqlite::api::StorageError::Corruption(format!(
            "stored wallet configuration failed normalization: {error}"
        ))
    })?;
    WalletMember::shared_bip329_origin(normalized.members.iter().map(|entry| &entry.member))
        .map_err(|error| {
            clams_storage_sqlite::api::StorageError::Corruption(format!(
                "stored wallet descriptor failed BIP-329 origin derivation: {error}"
            ))
        })
}

pub(super) fn require_wallet(
    descriptor: ConnectionDescriptor,
) -> Result<(ConnectionRecord, ConnectionConfigurationRecord), WalletConnectionError> {
    if !matches!(
        descriptor.connection.kind,
        ConnectionKind::XPub | ConnectionKind::Descriptor
    ) {
        return Err(WalletConnectionError::WrongConnectionKind);
    }
    if descriptor.connection.state != ConnectionState::Active {
        return Err(WalletConnectionError::InactiveConnection);
    }
    let configuration = descriptor
        .configuration
        .ok_or(WalletConnectionError::MissingConfiguration)?;
    Ok((descriptor.connection, configuration))
}

pub(super) fn normalize_settings(
    settings: &ConnectionSettings,
) -> Result<NormalizedWallet, WalletConnectionError> {
    match settings {
        ConnectionSettings::BitcoinXpub(value) => normalize_xpub(value),
        ConnectionSettings::BitcoinDescriptor(value) => normalize_descriptors(value),
        ConnectionSettings::Nwc(_)
        | ConnectionSettings::CoreLn(_)
        | ConnectionSettings::Lnd(_)
        | ConnectionSettings::Phoenixd(_)
        | ConnectionSettings::LiquidDescriptor(_)
        | ConnectionSettings::BitcoinAddress(_)
        | ConnectionSettings::Plugin(_)
        | ConnectionSettings::Custom(_)
        | _ => Err(WalletConnectionError::WrongConnectionKind),
    }
}

pub(super) fn require_canonical_settings(
    configuration: &ConnectionConfiguration,
) -> Result<NormalizedWallet, WalletConnectionError> {
    let settings = configuration
        .settings
        .as_ref()
        .ok_or(WalletConnectionError::MissingConfiguration)?;
    let normalized = normalize_settings(settings)?;
    if &normalized.settings != settings {
        return Err(WalletConnectionError::InvalidConfiguration);
    }
    Ok(normalized)
}

const fn format(field: &'static str, expected: &'static str) -> ConfigurationReason {
    ConfigurationReason::field(field, FieldProblem::Format { expected })
}

pub(super) fn normalize_xpub(
    input: &BitcoinXpubConnectionConfiguration,
) -> Result<NormalizedWallet, WalletConnectionError> {
    input.check().map_err(ConfigurationRejection::new)?;
    validate_definition_inputs(
        input.definitions.iter().map(|definition| {
            definition
                .xpub
                .len()
                .saturating_add(definition.suffix.len())
                .saturating_add(definition.origin.as_ref().map_or(0, |origin| {
                    origin.fingerprint.len().saturating_add(origin.path.len())
                }))
        }),
        input,
    )?;
    let definition_limits = definition_limits()?;
    let mut definitions = Vec::with_capacity(input.definitions.len());
    let mut members = Vec::with_capacity(input.definitions.len());
    let mut ids = BTreeSet::new();
    for raw_definition in &input.definitions {
        let xpub = parse_xpub(&raw_definition.xpub)?.xpub();
        let suffix = DerivationPath::from_str(&raw_definition.suffix).map_err(
            ConfigurationRejection::caused(format(
                "definitions.suffix",
                "a derivation path such as m/0",
            )),
        )?;
        let origin = raw_definition
            .origin
            .as_ref()
            .map(parse_origin)
            .transpose()?;
        let spec = XpubSpec::try_new(
            xpub,
            origin.clone(),
            suffix.clone(),
            script_type(raw_definition.script_type)?,
            wildcard(raw_definition.wildcard)?,
        );
        let spec = spec.map_err(ConfigurationRejection::caused(
            ConfigurationRule::UnsupportedXpubDerivation,
        ))?;
        let wallet = WalletDefinition::from_xpub_specs(input.network, &[spec], definition_limits)
            .map_err(ConfigurationRejection::caused(format(
            "definitions.xpub",
            "a public extended key for the configured network",
        )))?;
        let member = wallet
            .members()
            .first()
            .cloned()
            .ok_or(WalletConnectionError::InvalidConfiguration)?;
        let target = normalize_target(&raw_definition.target, member.is_ranged())?;
        if !ids.insert((member.id(), target.0.start, target.0.end)) {
            return reject(ConfigurationRule::DuplicateWalletMember);
        }
        let canonical_origin = origin.map(|(fingerprint, path)| XpubOrigin {
            fingerprint: fingerprint.to_string(),
            path: path_text(&path),
        });
        definitions.push(XpubWalletDefinition {
            xpub: xpub.to_string(),
            origin: canonical_origin,
            suffix: path_text(&suffix),
            script_type: raw_definition.script_type,
            wildcard: raw_definition.wildcard,
            target: target.0.clone(),
        });
        members.push(NormalizedMember {
            member,
            target: target.0,
            discovery_target: target.1,
        });
    }
    reject_overlapping_ranges(&members)?;
    let configuration = BitcoinXpubConnectionConfiguration {
        network: input.network,
        definitions,
        source_id: input.source_id,
    };
    Ok(NormalizedWallet {
        settings: ConnectionSettings::BitcoinXpub(configuration),
        network: input.network,
        source_id: input.source_id,
        members,
    })
}

pub(super) fn normalize_descriptors(
    input: &BitcoinDescriptorConnectionConfiguration,
) -> Result<NormalizedWallet, WalletConnectionError> {
    input.check().map_err(ConfigurationRejection::new)?;
    validate_definition_inputs(
        input
            .definitions
            .iter()
            .map(|definition| definition.descriptor.len()),
        input,
    )?;
    let limits = definition_limits()?;
    let mut members = Vec::new();
    let mut ids = BTreeSet::new();
    let mut definitions = Vec::with_capacity(input.definitions.len());
    for raw_definition in &input.definitions {
        let wallet = WalletDefinition::from_descriptors(
            input.network,
            &[raw_definition.descriptor.as_str()],
            limits,
        )
        .map_err(ConfigurationRejection::caused(format(
            "definitions.descriptor",
            "a public Bitcoin output descriptor for the configured network",
        )))?;
        let too_many = ConfigurationRule::TooManyWalletMembers {
            max: MAX_WALLET_MEMBERS,
        };
        let expanded = members
            .len()
            .checked_add(wallet.members().len())
            .ok_or(ConfigurationRejection::from(too_many))?;
        if expanded > MAX_WALLET_MEMBERS {
            return reject(too_many);
        }
        definitions.push(raw_definition.clone());
        for member in wallet.members() {
            let target = normalize_target(&raw_definition.target, member.is_ranged())?;
            if !ids.insert((member.id(), target.0.start, target.0.end)) {
                return reject(ConfigurationRule::DuplicateWalletMember);
            }
            members.push(NormalizedMember {
                member: member.clone(),
                target: target.0,
                discovery_target: target.1,
            });
        }
    }
    reject_overlapping_ranges(&members)?;
    let configuration = BitcoinDescriptorConnectionConfiguration {
        network: input.network,
        definitions,
        source_id: input.source_id,
    };
    Ok(NormalizedWallet {
        settings: ConnectionSettings::BitcoinDescriptor(configuration),
        network: input.network,
        source_id: input.source_id,
        members,
    })
}

fn normalize_target(
    value: &WalletDiscoveryTarget,
    ranged: bool,
) -> Result<(WalletDiscoveryTarget, DiscoveryTarget), WalletConnectionError> {
    let range = clams_bitcoin_wallet::definition::DerivationRange::try_new(value.start, value.end)
        .map_err(ConfigurationRejection::caused(format(
            "definitions.target",
            "an unhardened half-open range with end above start",
        )))?;
    if !ranged
        && (value.start != 0 || value.end != 1 || value.policy != WalletDiscoveryPolicy::Finite)
    {
        return reject(ConfigurationRule::FixedMemberTarget);
    }
    let target = match value.policy {
        WalletDiscoveryPolicy::Finite => DiscoveryTarget::finite(range),
        WalletDiscoveryPolicy::GapLimited { gap_limit } => DiscoveryTarget::gap_limited(
            range,
            GapLimit::try_new(gap_limit).map_err(ConfigurationRejection::caused(format(
                "definitions.target.policy.gap_limited.gap_limit",
                "a positive unhardened index count",
            )))?,
        ),
        _ => return Err(WalletConnectionError::InvalidConfiguration),
    };
    Ok((value.clone(), target))
}

#[doc = r" Canonical text of a derivation path; the empty path is written `m`, never as empty text."]
fn path_text(path: &DerivationPath) -> String {
    if path.is_master() {
        return "m".to_owned();
    }
    path.to_string()
}

fn parse_origin(
    origin: &XpubOrigin,
) -> Result<(Fingerprint, DerivationPath), WalletConnectionError> {
    Ok((
        Fingerprint::from_str(&origin.fingerprint).map_err(ConfigurationRejection::caused(
            format(
                "definitions.origin.fingerprint",
                "an 8-digit hexadecimal fingerprint",
            ),
        ))?,
        DerivationPath::from_str(&origin.path).map_err(ConfigurationRejection::caused(format(
            "definitions.origin.path",
            "a derivation path such as m/84h/1h/0h",
        )))?,
    ))
}

fn parse_xpub(encoded: &str) -> Result<ParsedXpub, WalletConnectionError> {
    ParsedXpub::parse(encoded)
        .map_err(ConfigurationRejection::caused(format(
            "definitions.xpub",
            "a public extended key (xpub, ypub, zpub, tpub, upub or vpub)",
        )))
        .map_err(Into::into)
}

const fn wallet_script_type(value: ScriptType) -> Option<WalletScriptType> {
    match value {
        ScriptType::Pkh => Some(WalletScriptType::Pkh),
        ScriptType::ShWpkh => Some(WalletScriptType::ShWpkh),
        ScriptType::Wpkh => Some(WalletScriptType::Wpkh),
        ScriptType::Tr => Some(WalletScriptType::Tr),
        _ => None,
    }
}

fn script_type(value: WalletScriptType) -> Result<ScriptType, WalletConnectionError> {
    match value {
        WalletScriptType::Pkh => Ok(ScriptType::Pkh),
        WalletScriptType::ShWpkh => Ok(ScriptType::ShWpkh),
        WalletScriptType::Wpkh => Ok(ScriptType::Wpkh),
        WalletScriptType::Tr => Ok(ScriptType::Tr),
        _ => Err(WalletConnectionError::InvalidConfiguration),
    }
}
fn wildcard(value: XpubWildcard) -> Result<CoreWildcard, WalletConnectionError> {
    match value {
        XpubWildcard::None => Ok(CoreWildcard::None),
        XpubWildcard::Unhardened => Ok(CoreWildcard::Unhardened),
        _ => Err(WalletConnectionError::InvalidConfiguration),
    }
}
