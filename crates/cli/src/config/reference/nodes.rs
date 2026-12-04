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
        "Select the Bitcoin backend from clams onchain list that supplies the node wallet's chain history. Omit to use the only Bitcoin source. If none exists, run clams onchain add --chain bitcoin first.",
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
            "Each sync reads the node's full history. REST and gRPC use {}. Lightning Node Connect uses --lnc-pairing-file; run clams config connection add lnd --input lnc-pairing for its JSON fields and example.",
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

pub(super) fn lnc_pairing() -> Reference {
    reference(
        "Pass this JSON file to --lnc-pairing-file with --config FILE (transport lnc) on connection add lnd or connection update. The file is at most 64 KiB, rejects unknown fields, and is stored privately apart from public settings. Clams validates the pairing phrase and keys locally and pins the authenticated peer key after the first sync.",
        vec![
            field(
                "server_host",
                "string",
                true,
                "LNC mailbox authority as host:port (no scheme, path or credentials), matching the connection endpoint.",
            ),
            field(
                "pairing_phrase",
                "string",
                true,
                "Ten-word Lightning Node Connect pairing phrase issued by the node's read-only LNC session.",
            ),
            field(
                "local_key",
                "hex string",
                true,
                "Client secp256k1 private key as 64 hexadecimal characters used to authenticate the LNC Noise session.",
            ),
            field(
                "remote_key",
                "hex string",
                false,
                "Optional compressed secp256k1 remote peer public key (66 hexadecimal characters). Omit or leave empty on first sync; Clams saves the authenticated peer automatically.",
            ),
        ],
        serde_json::json!({
            "server_host": "mailbox.terminal.lightning.today:443",
            "pairing_phrase": "<ten-word-lnc-pairing-phrase>",
            "local_key": "<64-hex-char-secp256k1-private-key>",
            "remote_key": ""
        }),
    )
}

pub(super) fn phoenixd() -> Reference {
    reference(
        "Use --password-file for the daemon's limited-access password. For millisatoshi-exact CSV payments, import its CSV export with clams connection import.",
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
