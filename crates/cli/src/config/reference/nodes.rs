#![doc = "Explains Lightning node configuration fields and transport-specific inputs."]

use super::{Field, Reference};
use super::{choice, conditional, examples, field, network, reference};

fn node_id() -> Field {
    field(
        "node_id",
        "public key",
        true,
        "Copy the node identity public key from your node. It identifies which node's history this connection represents.",
    )
}

fn onchain() -> Field {
    conditional(
        "onchain_source_id",
        "UUID",
        "several registered Bitcoin onchain sources exist",
        "Select the Bitcoin backend from clams-cli onchain list that supplies the node wallet's chain history. Omit to use the only Bitcoin source. If none exists, run clams-cli onchain add --chain bitcoin first.",
    )
}

pub(super) fn core_ln() -> Reference {
    reference(
        &format!(
            "Each sync reads the node's full history. Pass {}. REST supports --ca-file for a private CA.",
            crate::args::connection::node_help::core_ln_rune()
        ),
        vec![
            network(),
            node_id(),
            onchain(),
            choice(
                "transport",
                &["rest", "commando"],
                "Choose the interface enabled on your node. REST uses HTTPS and Commando connects directly over Noise.",
            ),
            field(
                "endpoint",
                "string",
                true,
                "REST HTTPS URL or Commando node_id@host:port. For Commando use the same public key as node_id.",
            ),
        ],
        examples::core_ln(),
    )
}

pub(super) fn lnd() -> Reference {
    reference(
        &format!(
            "Each sync reads the node's full history. REST and gRPC use {}. Lightning Node Connect uses --lnc-pairing-file.",
            crate::args::connection::node_help::lnd_macaroon()
        ),
        vec![
            network(),
            node_id(),
            onchain(),
            choice(
                "transport",
                &["rest", "grpc", "lnc"],
                "Choose the interface exposed by your node. lnc uses a paired Lightning Node Connect mailbox.",
            ),
            field(
                "endpoint",
                "string",
                true,
                "REST HTTPS URL, gRPC HTTPS origin with an explicit port and no path, or LNC mailbox host:port.",
            ),
        ],
        examples::lnd(),
    )
}

pub(super) fn phoenixd() -> Reference {
    reference(
        "Use --password-file for the daemon's limited-access password. For millisatoshi-exact CSV payments, import its CSV export with clams-cli connection import.",
        vec![
            network(),
            node_id(),
            field(
                "endpoint",
                "string",
                true,
                "Base URL for the Phoenixd HTTP API. Use --ca-file when the HTTPS endpoint uses a private CA.",
            ),
            field(
                "history_from_millis",
                "integer",
                true,
                "Inclusive earliest payment timestamp in Unix milliseconds. Use 0 to include all available payment history.",
            ),
        ],
        examples::phoenixd(),
    )
}
