#![doc = "Structured onboarding prompts, prerequisites, credentials and optional customizations per connection kind."]

use clams_engine::api::ConnectionKind;
use serde::Serialize;

#[doc = "Interview and setup metadata emitted on `clams.config.v1` connection references."]
#[derive(Serialize)]
pub(in crate::config) struct Onboarding {
    pub(in crate::config) recommended_command: &'static str,
    pub(in crate::config) prerequisites: &'static [&'static str],
    pub(in crate::config) credentials: &'static [&'static str],
    pub(in crate::config) optional_customizations: &'static [&'static str],
}

pub(super) fn for_kind(kind: ConnectionKind) -> Option<Onboarding> {
    match kind {
        ConnectionKind::CoreLn
        | ConnectionKind::Lnd
        | ConnectionKind::Phoenixd
        | ConnectionKind::Nwc => lightning_onboarding(kind),
        ConnectionKind::Address
        | ConnectionKind::XPub
        | ConnectionKind::Descriptor
        | ConnectionKind::LiquidDescriptor => wallet_onboarding(kind),
        ConnectionKind::Plugin
        | ConnectionKind::Custom
        | ConnectionKind::Phoenix
        | ConnectionKind::River => import_and_plugin_onboarding(kind),
        _ => None,
    }
}

fn lightning_onboarding(kind: ConnectionKind) -> Option<Onboarding> {
    Some(match kind {
        ConnectionKind::CoreLn => Onboarding {
            recommended_command: "clams connection add core-ln --label \"CLN Node\" --config cln.json --rune-file rune.txt",
            prerequisites: &[
                "An active Bitcoin onchain source (check `clams onchain list` or add one with `clams onchain add --kind electrum --label \"Electrum\" --url tcp://127.0.0.1:50001`).",
                "The node identity public key (`lightning-cli getinfo | jq -r .id`) and REST URL or Commando `node_id@host:port`.",
            ],
            credentials: &[
                "Read-only rune file via `--rune-file FILE` (create on CLN with `lightning-cli createrune` restricted to read-only list methods).",
                "Optional custom TLS CA via `--ca-file FILE` for self-signed REST certificates.",
            ],
            optional_customizations: &[
                "Resolve channel/wallet accounting questions via `clams connection policy set <id> --policy-file POLICY_FILE` (see `clams config connection policy set`).",
                "Route sync over Tor with `clams settings set --tor-proxy socks5h://127.0.0.1:9050`.",
                "Measure routing yield with `clams report lightning-pnl <id>`.",
            ],
        },
        ConnectionKind::Lnd => Onboarding {
            recommended_command: "clams connection add lnd --label \"LND Node\" --config lnd.json --macaroon-file readonly.macaroon --ca-file tls.cert",
            prerequisites: &[
                "An active Bitcoin onchain source (check `clams onchain list` or add one with `clams onchain add`).",
                "The node identity public key (`lncli getinfo | jq -r .identity_pubkey`) and REST URL, gRPC HTTPS origin or LNC mailbox host:port.",
            ],
            credentials: &[
                "For REST or gRPC: read-only macaroon via `--macaroon-file FILE` (typically `readonly.macaroon`) and optional TLS CA via `--ca-file FILE` (`tls.cert`).",
                "For LNC (`transport: \"lnc\"`): pairing JSON via `--lnc-pairing-file FILE` (see `clams config connection add lnd --input lnc-pairing`).",
            ],
            optional_customizations: &[
                "Customize channel/wallet accounting choices via `clams connection policy set <id> --policy-file POLICY_FILE`.",
                "Route sync over Tor with `clams settings set --tor-proxy socks5h://127.0.0.1:9050`.",
                "Measure routing yield with `clams report lightning-pnl <id>`.",
            ],
        },
        ConnectionKind::Phoenixd => Onboarding {
            recommended_command: "clams connection add phoenixd --label \"Phoenixd\" --endpoint http://127.0.0.1:9740 --node-id '<nodeId>' --password-file limited-password.txt",
            prerequisites: &[
                "The daemon's HTTP endpoint and node public key (`phoenix-cli getinfo`).",
            ],
            credentials: &[
                "Limited-access HTTP password saved in a file via `--password-file FILE` (`http-password-limited-access` from `phoenix.conf`).",
                "Optional TLS CA via `--ca-file FILE` for private HTTPS endpoints.",
            ],
            optional_customizations: &[
                "Restrict start time with `--history-from-millis <MS>`.",
                "For millisatoshi-exact CSV fees, register a separate import-only connection (`clams connection add phoenixd --label \"Phoenixd CSV\"`) and import with `clams connection import <id> FILE`.",
            ],
        },
        ConnectionKind::Nwc => Onboarding {
            recommended_command: "clams connection add nwc --label \"Alby Hub\" --pairing-file nwc-uri.txt",
            prerequisites: &[
                "A read-only Nostr Wallet Connect pairing URI (`nostr+walletconnect://...`) exported from the wallet.",
            ],
            credentials: &[
                "Save the pairing URI in a file and pass `--pairing-file FILE` (Clams keeps the client secret apart from public settings).",
                "Optional private relay CA via `--ca-file FILE`.",
            ],
            optional_customizations: &[
                "Tag and annotate synced payments with `clams metadata set <EVENT_ID> --note ... --tag ...`.",
                "Link cross-wallet transfers with `clams journals transfer link`.",
            ],
        },
        ConnectionKind::Address
        | ConnectionKind::XPub
        | ConnectionKind::Descriptor
        | ConnectionKind::LiquidDescriptor
        | ConnectionKind::Plugin
        | ConnectionKind::Custom
        | ConnectionKind::Phoenix
        | ConnectionKind::River
        | _ => return None,
    })
}

fn wallet_onboarding(kind: ConnectionKind) -> Option<Onboarding> {
    Some(match kind {
        ConnectionKind::Address => Onboarding {
            recommended_command: "clams connection add address --label \"Treasury\" --address bc1q...",
            prerequisites: &[
                "An active Bitcoin onchain source (check `clams onchain list` or add one with `clams onchain add`).",
                "One to 100 public Bitcoin addresses (repeat `--address` or use `--config FILE`).",
            ],
            credentials: &[
                "None (watch-only public addresses; no private keys are ever accepted).",
            ],
            optional_customizations: &[
                "Customize spend/receive classification with `clams connection policy set <id> --policy-file POLICY_FILE`.",
                "Assign specific lots or third-party custody with `clams designation set` or `clams metadata custody set`.",
            ],
        },
        ConnectionKind::XPub => Onboarding {
            recommended_command: "clams connection add xpub --label \"Cold Storage\" --xpub-file xpub.txt --script-type wpkh",
            prerequisites: &[
                "An active Bitcoin onchain source (check `clams onchain list` or add one with `clams onchain add`).",
                "Account extended public key (xpub/ypub/zpub or standard xpub with `--script-type pkh|sh-wpkh|wpkh|tr`).",
            ],
            credentials: &[
                "None (watch-only public key; never supply private extended keys or seed phrases).",
            ],
            optional_customizations: &[
                "Repeat `--script-type` (or pass comma-separated values) to scan one xpub across multiple script types; use `--config FILE` for distinct account xpubs per script type, custom paths, or custom gap limits.",
                "Inspect derived transactions with `clams connection records list <id> --kind transactions`.",
            ],
        },
        ConnectionKind::Descriptor => Onboarding {
            recommended_command: "clams connection add descriptor --label \"Multisig\" --descriptor-file wallet.txt",
            prerequisites: &[
                "An active Bitcoin onchain source (check `clams onchain list` or add one with `clams onchain add`).",
                "Public output descriptor(s) (receive via `--descriptor-file` and optional change via `--change-descriptor-file`, or pass `--config FILE`).",
            ],
            credentials: &["None (watch-only public descriptors only; never supply private keys)."],
            optional_customizations: &[
                "Adjust discovery range/gap limits via `--gap-limit` / `--end-exclusive` or `--config FILE` (run `clams config connection add descriptor --example`).",
                "Apply connection policy rules via `clams connection policy set <id> --policy-file POLICY_FILE`.",
            ],
        },
        ConnectionKind::LiquidDescriptor => Onboarding {
            recommended_command: "clams connection add liquid-descriptor --label \"Liquid\" --descriptor-file receive.txt --descriptor-file change.txt",
            prerequisites: &[
                "An active Liquid onchain source (`clams onchain add --chain liquid --kind esplora --label \"Liquid\" --url https://blockstream.info/liquid/api`).",
                "Watch-only Liquid confidential descriptor(s) `ct(slip77(...),elwpkh(...))`, `elsh(wpkh(...))` or `eltr(...)`.",
            ],
            credentials: &[
                "The SLIP-77 viewing key inside the descriptor lets Clams unblind confidential amounts locally without spending authority.",
            ],
            optional_customizations: &[
                "Register non-L-BTC Liquid assets if needed (`clams asset list`), and review Liquid issues with `clams journals issues list`.",
            ],
        },
        ConnectionKind::CoreLn
        | ConnectionKind::Lnd
        | ConnectionKind::Phoenixd
        | ConnectionKind::Nwc
        | ConnectionKind::Plugin
        | ConnectionKind::Custom
        | ConnectionKind::Phoenix
        | ConnectionKind::River
        | _ => return None,
    })
}

fn import_and_plugin_onboarding(kind: ConnectionKind) -> Option<Onboarding> {
    Some(match kind {
        ConnectionKind::Plugin => Onboarding {
            recommended_command: "clams connection add plugin --label \"Exchange\" --plugin <PLUGIN_ID> --authorize",
            prerequisites: &[
                "Install the connector plugin first (`clams plugin install <PLUGIN_ID> --yes`) and inspect its options (`clams plugin get <PLUGIN_ID> --json`).",
                "For paid plugins, fetch a license (`clams plugin license fetch <PLUGIN_ID>`).",
            ],
            credentials: &[
                "Browser OAuth/approval via `--authorize` (or later `clams connection authorize <id>`), or API credential file via `--credential-file FILE` when the plugin supports it.",
            ],
            optional_customizations: &[
                "Pass plugin-specific options with `--option KEY=VALUE` and self-hosted endpoints with `--endpoint URL`.",
            ],
        },
        ConnectionKind::Custom => Onboarding {
            recommended_command: "clams connection add custom --label \"Exchange CSV\" --template <TEMPLATE_ID>",
            prerequisites: &[
                "Either an installed CSV template (`clams plugin list`) or a Custom mapping JSON file (`clams config connection import --example > mapping.json`).",
            ],
            credentials: &["None (offline file import)."],
            optional_customizations: &[
                "Preview any CSV before writing with `clams connection import <id> FILE --dry-run`.",
                "Import whole folders of monthly CSV exports by passing a directory path to `clams connection import <id> DIR`.",
            ],
        },
        ConnectionKind::Phoenix => Onboarding {
            recommended_command: "clams connection add phoenix --label \"Phoenix\"",
            prerequisites: &["An exported CSV statement file from the Phoenix mobile wallet."],
            credentials: &["None (offline file import)."],
            optional_customizations: &[
                "Preview before importing with `clams connection import <id> FILE --dry-run`.",
                "Correct previously imported statement rows using `--correction EVENT_ID=REVISION`.",
            ],
        },
        ConnectionKind::River => Onboarding {
            recommended_command: "clams connection add river --label \"River\"",
            prerequisites: &["An exported CSV statement file from River."],
            credentials: &["None (offline file import)."],
            optional_customizations: &[
                "Preview before importing with `clams connection import <id> FILE --dry-run`.",
                "Correct previously imported statement rows using `--correction EVENT_ID=REVISION`.",
            ],
        },
        ConnectionKind::CoreLn
        | ConnectionKind::Lnd
        | ConnectionKind::Phoenixd
        | ConnectionKind::Nwc
        | ConnectionKind::Address
        | ConnectionKind::XPub
        | ConnectionKind::Descriptor
        | ConnectionKind::LiquidDescriptor
        | _ => return None,
    })
}
