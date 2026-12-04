#![doc = "Describes the files accepted by connection registration and statement import."]

mod custom;
mod mapped;
pub(super) use mapped::mapping;
mod examples;
mod nodes;
mod wallets;

use crate::storage::CliResult;
use clams_engine::api::ConnectionKind;
use serde::Serialize;
use serde_json::Value;

pub(super) use custom::custom;

#[derive(Serialize)]
pub(super) struct Reference {
    pub(super) description: String,
    pub(super) fields: Vec<Field>,
    pub(super) example_configuration: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) example_json_input: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) example_csv: Option<&'static str>,
}

#[derive(Serialize)]
pub(super) struct Field {
    pub(super) path: String,
    #[serde(rename = "type")]
    pub(super) kind: &'static str,
    pub(super) required: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) required_when: Option<&'static str>,
    pub(super) description: &'static str,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pub(super) choices: &'static [&'static str],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) default: Option<Value>,
}

pub(super) fn connection(kind: &str) -> CliResult<Reference> {
    use ConnectionKind as Kind;
    let kind: Kind = kind.parse().map_err(crate::failure::context(
        "unknown connection configuration; run clams connection add --help to list the kinds",
    ))?;
    Ok(match kind {
        Kind::CoreLn => nodes::core_ln(),
        Kind::Lnd => nodes::lnd(),
        Kind::Phoenixd => nodes::phoenixd(),
        Kind::Address => wallets::address(),
        Kind::Descriptor | Kind::XPub => wallets::bitcoin(kind == Kind::XPub),
        Kind::LiquidDescriptor => wallets::liquid(),
        Kind::Nwc => without_config(
            "Save the wallet's nostr+walletconnect pairing URI in a file and pass --pairing-file FILE. The URI supplies the service public key, relay URLs and client secret. Supply --ca-file for a private relay CA. Sync reads the wallet's network.",
        ),
        Kind::Plugin => without_config(
            "Use clams plugin list to choose an installed connector, register it with --plugin ID, then run clams connection authorize LABEL.",
        ),
        Kind::Custom => without_config(
            "Register the connection with --template ID or --mapping FILE, then import exports with clams connection import. Run clams config connection import for the mapping fields and a matching CSV example.",
        ),
        Kind::Phoenix | Kind::River => without_config(
            "Register the connection, then import an exported CSV. Run clams connection import --help for its inputs.",
        ),
        _ => without_config("Unsupported connection kind."),
    })
}

fn without_config(description: &str) -> Reference {
    reference(description, Vec::new(), Value::Null)
}

pub(super) fn reference(description: &str, fields: Vec<Field>, example: Value) -> Reference {
    Reference {
        description: description.to_owned(),
        fields,
        example_configuration: example,
        example_json_input: None,
        example_csv: None,
    }
}

pub(super) fn field(
    path: &str,
    kind: &'static str,
    required: bool,
    description: &'static str,
) -> Field {
    Field {
        path: path.to_owned(),
        kind,
        required,
        description,
        required_when: None,
        choices: &[],
        default: None,
    }
}

fn conditional(
    path: &str,
    kind: &'static str,
    when: &'static str,
    description: &'static str,
) -> Field {
    Field {
        required_when: Some(when),
        ..field(path, kind, false, description)
    }
}

fn choice(path: &str, choices: &'static [&'static str], description: &'static str) -> Field {
    Field {
        choices,
        ..field(path, "string", true, description)
    }
}

fn network() -> Field {
    choice(
        "network",
        &["bitcoin", "testnet", "testnet4", "signet", "regtest"],
        "Select the network of the wallet or node. Use bitcoin for mainnet.",
    )
}
