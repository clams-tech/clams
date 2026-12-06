#![doc = r" Help text naming the read-only credentials Lightning node connections need."]

use clams_engine::connections::{ClnCreateRuneCommand, LndBakeMacaroonCommand};

#[doc = r" `connection add core-ln --help` text, with the exact rune Clams accepts."]
pub(crate) fn core_ln_add() -> String {
    format!(
        "Example:\n  clams connection add core-ln --label Home --endpoint https://localhost:3010 --node-id '<id>' --rune-file rune.txt --ca-file ca.pem\n  clams connection add core-ln --label Commando --transport commando --endpoint '<id>@127.0.0.1:9735' --rune-file rune.txt\n  clams connection add core-ln --label Offline\n\nCopy id from lightning-cli getinfo. Omit --transport for REST; pass --transport commando for direct Noise connections (`--node-id` is inferred from `<id>@host:port` when omitted). Omit --endpoint and --config to register an offline connection for raw JSON exports with clams connection import --dataset. Each sync reads the node's full history so its balance can be accounted for: invoices, payments, forwards, channel and chain movements, wallet outputs and transactions, and open and closed channels. The rune must be read-only and allow every method Clams calls, or registration is rejected naming the missing methods. Create one with:\n  {ClnCreateRuneCommand}\nCore Lightning's built-in readonly rune also works. The node's chain history comes from a Bitcoin onchain source: pass --source SOURCE, or omit it when exactly one is registered (see clams onchain add). Run clams config connection add core-ln for JSON settings. JSON uses schema clams.connection-add.v1."
    )
}

#[doc = r" `connection add lnd --help` text, with the exact macaroon Clams accepts."]
pub(crate) fn lnd_add() -> String {
    format!(
        "Example:\n  clams connection add lnd --label Home --endpoint https://localhost:10009 --node-id '<identity_pubkey>' --macaroon-file clams-lnd.macaroon --ca-file tls.cert\n  clams connection add lnd --label Offline\n\nCopy identity_pubkey from lncli getinfo. The endpoint shortcut registers a gRPC connection offline; choose --transport rest for the REST interface. Omit --endpoint and --config to register an offline connection for raw JSON exports with clams connection import --dataset. Each sync reads the node's full history so its balance can be accounted for: invoices, payments, forwards, wallet transactions, and open and closed channels. The macaroon must be read-only and authorize every method Clams calls, or registration is rejected naming the missing permissions. Bake one with:\n  {LndBakeMacaroonCommand}\nLND's readonly.macaroon also works. The node's chain history comes from a Bitcoin onchain source: pass --source SOURCE, or omit it when exactly one is registered (see clams onchain add). Use --config FILE with --lnc-pairing-file FILE for Lightning Node Connect. Run clams config connection add lnd for settings fields and clams config connection add lnd --input lnc-pairing for the LNC pairing JSON fields. JSON uses schema clams.connection-add.v1."
    )
}

#[doc = r" The core-ln credential sentence shared by configure help and the config reference."]
pub(crate) fn core_ln_rune() -> String {
    format!(
        "--rune-file with one read-only rune that allows every method Clams calls, created with {ClnCreateRuneCommand} (the built-in readonly rune also works)"
    )
}

#[doc = r" The lnd macaroon sentence shared by configure help and the config reference."]
pub(crate) fn lnd_macaroon() -> String {
    format!(
        "--macaroon-file with a read-only macaroon that authorizes every method Clams calls, baked with {LndBakeMacaroonCommand} (readonly.macaroon also works)"
    )
}
