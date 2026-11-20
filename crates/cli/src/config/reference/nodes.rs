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
    field(
        "onchain_source_id",
        "UUID",
        false,
        "Select a registered Bitcoin backend for onchain history associated with the node. Omit to leave this source unspecified.",
    )
}

pub(super) fn core_ln() -> Reference {
    reference(
        "Select a history profile supported by your read-only rune. Pass the rune using --rune-file FILE. REST supports --ca-file for a private CA.",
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
            choice(
                "sync_profile",
                &[
                    "settlement_history",
                    "settlement_and_native_movements",
                    "settlement_and_native_movements_and_peer_channels",
                    "native_history",
                ],
                "Choose settlement_history for invoices, forwards and outgoing payments. The next two add native movements, then peer channel snapshots. Use native_history for wallet outputs, transactions and channel history as well.",
            ),
        ],
        examples::core_ln(),
    )
}

pub(super) fn lnd() -> Reference {
    let profile = Field {
        default: Some(serde_json::json!({"kind":"settlement_history"})),
        ..field(
            "profile",
            "object",
            false,
            "Omit to sync settlement history. Select settlement_and_native to acquire wallet transactions and channel snapshots too.",
        )
    };
    reference(
        "REST and gRPC use --macaroon-file. Lightning Node Connect uses --lnc-pairing-file. See connection configure --help for credential file requirements.",
        vec![
            network(),
            node_id(),
            onchain(),
            profile,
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
            conditional(
                "profile.kind",
                "string",
                "profile is supplied",
                "settlement_history acquires invoices, payments and forwards. settlement_and_native adds wallet transactions and channel snapshots.",
            ),
            conditional(
                "profile.transaction_start_height",
                "integer",
                "profile.kind is settlement_and_native",
                "Inclusive first block height for wallet transactions, from 0 through 2147483647. Use 0 for history from genesis.",
            ),
        ],
        examples::lnd(),
    )
}

pub(super) fn phoenixd() -> Reference {
    reference(
        "Use --password-file for the daemon's limited-access password. For millisatoshi-exact CSV payments, use clams-cli connection import phoenixd.",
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
