#![doc = r" How a log field is written, chosen from its name: as is, masked, withheld or scrubbed."]
#![doc = r""]
#![doc = r" Call sites name fields by what they hold (`txid`, `amount_msat`, `endpoint`, `label`, ...)."]
#![doc = r" Names this table does not know are scrubbed like free text, so an unexpected field can"]
#![doc = r" never print a recognizable address, identifier, host, path or amount."]

use super::mask::Kind;

#[doc = r" The treatment of one field value."]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Treatment {
    Visible,
    Mask(Kind),
    Withhold,
    Scrub,
}

#[doc = r" Field names whose values never identify the user or their funds."]
const VISIBLE: &[&str] = &[
    "run",
    "command",
    "flags",
    "version",
    "os",
    "arch",
    "provider",
    "kind",
    "stage",
    "outcome",
    "attempt",
    "status",
    "method",
    "network",
    "chain",
    "mode",
    "phase",
    "operation",
    "source",
    "plugin",
    "level",
    "reason",
    "disposition",
    "progress",
    "full",
    "generation",
];

#[doc = r" Suffixes of counters and durations, which describe work, not funds."]
const VISIBLE_SUFFIXES: &[&str] = &["_count", "_us", "_ms", "_secs", "_bytes", "_index"];

#[doc = r" Exact names of private values and their kinds, checked before any suffix rule."]
const MASKED: &[(&str, Kind)] = &[
    ("address", Kind::Address),
    ("txid", Kind::Txid),
    ("outpoint", Kind::Txid),
    ("xpub", Kind::Xpub),
    ("descriptor", Kind::Descriptor),
    ("script", Kind::Script),
    ("payment_hash", Kind::PaymentHash),
    ("preimage", Kind::PaymentHash),
    ("invoice", Kind::Invoice),
    ("bolt11", Kind::Invoice),
    ("offer", Kind::Invoice),
    ("pubkey", Kind::Pubkey),
    ("node_id", Kind::Pubkey),
    ("peer", Kind::Pubkey),
    ("channel_id", Kind::Channel),
    ("short_channel_id", Kind::Channel),
    ("scid", Kind::Channel),
    ("channel_point", Kind::Channel),
    ("endpoint", Kind::Host),
    ("url", Kind::Host),
    ("host", Kind::Host),
    ("server", Kind::Host),
    ("proxy", Kind::Host),
    ("label", Kind::Label),
    ("name", Kind::Label),
    ("tag", Kind::Label),
    ("note", Kind::Label),
    ("description", Kind::Label),
    ("path", Kind::Path),
    ("file", Kind::Path),
    ("dir", Kind::Path),
    ("root", Kind::Path),
];

#[doc = r" Name fragments of amounts and balances."]
const AMOUNT_FRAGMENTS: &[&str] = &[
    "amount", "balance", "fee", "value", "total", "sum", "price", "_sat", "_msat", "_btc",
];

#[doc = r" Name fragments of credentials; their values are never written, not even masked."]
const SECRET_FRAGMENTS: &[&str] = &[
    "rune",
    "macaroon",
    "secret",
    "password",
    "token",
    "credential",
    "mnemonic",
    "seed",
    "private",
];

#[doc = r" Returns the treatment of the field called `name`."]
pub(super) fn treatment(name: &str) -> Treatment {
    let lower = name.to_ascii_lowercase();
    if SECRET_FRAGMENTS
        .iter()
        .any(|fragment| lower.contains(fragment))
    {
        return Treatment::Withhold;
    }
    if let Some((_, kind)) = MASKED.iter().find(|(masked, _)| *masked == lower) {
        return Treatment::Mask(*kind);
    }
    if AMOUNT_FRAGMENTS
        .iter()
        .any(|fragment| lower.contains(fragment))
    {
        return Treatment::Mask(Kind::Amount);
    }
    if VISIBLE.contains(&lower.as_str())
        || VISIBLE_SUFFIXES
            .iter()
            .any(|suffix| lower.ends_with(suffix))
        || lower.ends_with("_id")
    {
        return Treatment::Visible;
    }
    Treatment::Scrub
}
