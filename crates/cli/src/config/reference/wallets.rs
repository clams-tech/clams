#![doc = "Explains address, extended-key and descriptor wallet configuration fields."]

use super::{Field, Reference};
use super::{choice, conditional, examples, field, network, reference};

fn source() -> Field {
    conditional(
        "source_id",
        "UUID",
        "several registered onchain sources serve this chain",
        "Select a backend from clams onchain list. Omit to use the only source on the chain. If none exists, run clams onchain add.",
    )
}

pub(super) fn address() -> Reference {
    reference(
        "Track the listed addresses. Add every address whose history you want to acquire.",
        vec![
            network(),
            source(),
            field(
                "addresses",
                "array of strings",
                true,
                "One to 100 Bitcoin addresses from the selected network. Use an xpub or descriptor to discover derived addresses.",
            ),
        ],
        examples::address(),
    )
}

fn target() -> [Field; 5] {
    [
        field(
            "definitions[].target",
            "object",
            true,
            "Set the discovery range and stopping rule. A fixed key or descriptor requires start 0, end 1 and finite policy.",
        ),
        field(
            "definitions[].target.start",
            "integer",
            true,
            "First included child index. Use 0 to start at the first address.",
        ),
        field(
            "definitions[].target.end",
            "integer",
            true,
            "Exclusive upper bound, greater than start and at most 2147483648. With start 0, end 100 covers indices 0 through 99.",
        ),
        field(
            "definitions[].target.policy",
            "string or object",
            true,
            r#"Use "finite" to scan the entire range. Use {"gap_limited":{"gap_limit":20}} to stop after 20 consecutive unused indexes within the range."#,
        ),
        conditional(
            "definitions[].target.policy.gap_limited.gap_limit",
            "integer",
            "policy selects gap_limited",
            "Consecutive unused addresses that end discovery, from 1 through 2147483648. Choose a gap large enough to reach past unused addresses in your wallet.",
        ),
    ]
}

pub(super) fn bitcoin(xpub: bool) -> Reference {
    let mut fields = vec![
        network(),
        source(),
        field(
            "definitions",
            "array of objects",
            true,
            "Include the branches and script types your wallet uses. Each definition has its own scan target.",
        ),
    ];
    let (description, example) = if xpub {
        fields.extend([
            field("definitions[].xpub", "string", true, "Account or branch extended public key (xpub, ypub, zpub, Ypub, Zpub, tpub, upub, vpub, Upub or Vpub) exported by your wallet. SLIP-132 keys are normalized to canonical xpub/tpub. Use the key for this script type and branch."),
            choice("definitions[].script_type", &["pkh", "sh_wpkh", "wpkh", "tr"], "Choose the address format used by the wallet: legacy, wrapped SegWit, native SegWit or Taproot, respectively. Add another definition for each other format."),
            field("definitions[].suffix", "derivation path", true, "Path relative to this extended key. For a conventional account xpub, m/0 selects receive and m/1 selects change. Use m to select the key itself."),
            choice("definitions[].wildcard", &["unhardened", "none"], "Use unhardened to derive successive child addresses after the suffix. Use none for a fixed key."),
            field("definitions[].origin", "object", false, "Preserve the key provenance in a wallet export. Omitting it still derives addresses from the supplied key."),
            conditional("definitions[].origin.fingerprint", "hex string", "origin is supplied", "The four-byte master-key fingerprint from the wallet export, for example d34db33f."),
            conditional("definitions[].origin.path", "derivation path", "origin is supplied", "Path from the master key to the supplied xpub, for example m/84'/0'/0'."),
        ]);
        (
            "The example scans the first 100 native SegWit receive addresses of one mainnet account. Add a second definition with suffix m/1 for its change addresses. For a wallet with native and wrapped SegWit accounts, give each account its exported key and both branches, four definitions in total.",
            examples::xpub(),
        )
    } else {
        fields.push(field("definitions[].descriptor", "string", true, "Public Bitcoin output descriptor exported by your wallet. Include receive and change members to cover both branches."));
        (
            "Replace the example descriptor with your public descriptor. The example scans indices 0 through 99.",
            examples::descriptor(),
        )
    };
    fields.extend(target());
    reference(description, fields, example)
}

pub(super) fn liquid() -> Reference {
    reference(
        "The JSON example covers indices 0 through 99 of one Liquid member. For wallet-exported text, repeat --descriptor-file FILE for every receive and change branch and set --end-exclusive. Use JSON when branches need different ranges. Sync determines the Liquid network.",
        vec![
            source(),
            conditional(
                "policy_asset",
                "asset ID",
                "syncing a network other than Liquid mainnet or testnet",
                "Supply the network's native L-BTC asset ID. Clams knows the mainnet and testnet IDs.",
            ),
            field(
                "members",
                "array of objects",
                true,
                "One to four watch-only members covering up to 100 derived scripts in total.",
            ),
            field(
                "members[].descriptor",
                "string",
                true,
                "Copy the wallet's ct(slip77(...),elwpkh(...)) export, including its checksum if present. Each member uses a compressed public key or single-path public extended key. The private viewing material lets Clams read confidential amounts.",
            ),
            field(
                "members[].start",
                "integer",
                true,
                "First included derivation index, commonly 0.",
            ),
            field(
                "members[].end_exclusive",
                "integer",
                true,
                "First excluded index. Choose the range used by this wallet member.",
            ),
        ],
        examples::liquid_descriptor(),
    )
}
