#![doc = "Describes the Bitcoin channel funding and cooperative close inputs accepted in a wallet policy."]

use super::{Field, field};

const EVIDENCE: &str = "object {source, record}";
const OUTPOINT: &str = "object {txid, vout}";
const TXID: &str = "Canonical lowercase Bitcoin transaction ID.";
const PAYLOAD: &str = "Give bytes (original bytes as lowercase hex), encoding (json, protobuf, bitcoin_consensus or opaque_bytes) and length (number of decoded bytes).";
const PARTY: &str = r#"Each of the two parties requires funding_key (public key), evidence ({source, record}) and party. Use {"kind":"owned","value":{"lightning_wallet":"<UUID>","onchain_wallet":"<UUID>"}} for paired owned connections, {"kind":"external"} for a known outside party, or {"kind":"unknown"} for unresolved ownership."#;

pub(super) fn fields() -> Vec<Field> {
    let mut fields = Vec::new();
    for prefix in ["bitcoin.funding", "bitcoin.closing.application"] {
        fields.extend([
            field(&format!("{prefix}.txid"), "string", true, TXID),
            field(&format!("{prefix}.evidence"), EVIDENCE, true, "Identify this application by two strings, the observing source and its record identifier. Use these two keys for every evidence reference."),
            field(&format!("{prefix}.original"), "object", true, PAYLOAD),
            field(&format!("{prefix}.observed_transaction"), EVIDENCE, true, "Identify the exact retained transaction observation. For a Bitcoin wallet CSV transaction, use source chain-wallet-feed:<wallet UUID> and record chain-archive:<wallet UUID>:tx:<txid>."),
            field(&format!("{prefix}.active_spend"), "object", false, "Supply only when independent current-chain evidence selects this transaction among candidate spends."),
        ]);
        fields.extend(active_spend(prefix));
    }
    fields.extend(funding());
    fields.extend(closing());
    fields
}

fn active_spend(prefix: &str) -> impl Iterator<Item = Field> + '_ {
    [
        ("txid", "string", "Selected transaction ID, matching this application."),
        ("block_hash", "string", "Bitcoin block hash of the selected transaction's inclusion block."),
        ("height", "unsigned integer", "Height of the inclusion block."),
        ("timestamp", "object", "Time of the inclusion block. Supply signed Unix seconds and nanoseconds from 0 through 999999999 in the seconds and nanoseconds keys."),
        ("tip_hash", "string", "Block hash of the active tip used by the assertion."),
        ("tip_height", "unsigned integer", "Height of that tip, at least the inclusion height."),
        ("evidence", EVIDENCE, "Identify the independent record that selected this spend."),
        ("payload", "object", PAYLOAD),
        ("chain_evidence", EVIDENCE, "Identify the record supporting the chain tip and ancestry used to select the spend."),
    ].into_iter().map(move |(name, kind, description)| field(&format!("{prefix}.active_spend.{name}"), kind, true, description))
}

fn funding() -> Vec<Field> {
    vec![
        field(
            "bitcoin.funding.protocol",
            "array",
            true,
            "List protocol observations per funding output. An empty list records no observations.",
        ),
        field(
            "bitcoin.funding.protocol[].evidence",
            EVIDENCE,
            true,
            "Identify the record supporting this protocol observation.",
        ),
        field(
            "bitcoin.funding.protocol[].outpoint",
            OUTPOINT,
            true,
            "Identify the funding output by transaction ID and zero-based output index.",
        ),
        field(
            "bitcoin.funding.protocol[].funding_keys",
            "array",
            false,
            "Supply the two funding public keys when known.",
        ),
        field(
            "bitcoin.funding.protocol[].terms",
            "object",
            false,
            r#"For single-funder terms give {"kind":"v1","value":{"funder":"<public-key>","push_msat":0}}. For dual contributions give {"kind":"v2","value":{"contributions":[...]}} with exactly two objects, each containing funding_key and amount_sat. Amounts are unsigned integers. Omit when protocol terms are unknown."#,
        ),
        field(
            "bitcoin.funding.channels",
            "array",
            true,
            "Bind each asserted funding output to the parties and policy. An empty list supplies no channel bindings.",
        ),
        field(
            "bitcoin.funding.channels[].outpoint",
            OUTPOINT,
            true,
            "Select the funding output this binding describes.",
        ),
        field("bitcoin.funding.channels[].parties", "array", true, PARTY),
        field(
            "bitcoin.funding.channels[].push_treatment",
            "object",
            true,
            r#"Use {"kind":"counterparty"} for value given to the other party or {"kind":"liquidity_fee"} for a liquidity fee."#,
        ),
        field(
            "bitcoin.funding.channels[].policy_evidence",
            EVIDENCE,
            true,
            "Identify the record supporting this channel policy.",
        ),
        field(
            "bitcoin.funding.fees",
            "array",
            true,
            "List explicit fee assertions, or supply an empty array when none are available.",
        ),
        field(
            "bitcoin.funding.fees[].source",
            "object",
            true,
            r#"Identify the fee payer with {"kind":"wallet","value":"<wallet-UUID>"}, {"kind":"external"} or {"kind":"unknown"}."#,
        ),
        field(
            "bitcoin.funding.fees[].treatment",
            "object",
            true,
            r#"Use {"kind":"mining"} for the miner fee or {"kind":"burn"} for an economic burn."#,
        ),
        field(
            "bitcoin.funding.fees[].amount_msats",
            "unsigned integer",
            true,
            "Fee amount in millisatoshis.",
        ),
        field(
            "bitcoin.funding.fees[].evidence",
            EVIDENCE,
            true,
            "Identify the record supporting this fee assertion.",
        ),
        field(
            "bitcoin.funding.claims",
            "array",
            false,
            "Omit for no historical delayed claims. For each direct claim give input_index (zero-based index in this transaction), commitment_txid (historical commitment transaction ID) and commitment_application (its evidence source and record).",
        ),
    ]
}

fn closing() -> Vec<Field> {
    vec![
        field(
            "bitcoin.closing.application",
            "object",
            true,
            "Describe the cooperative close and the records from which the protocol agreement can be determined.",
        ),
        field(
            "bitcoin.closing.application.funding_transaction",
            EVIDENCE,
            true,
            "Identify the archived parent funding transaction. Use the same wallet-feed evidence format as observed_transaction with the funding txid. Both references must point to archived transactions.",
        ),
        field("bitcoin.closing.application.parties", "array", true, PARTY),
        field(
            "bitcoin.closing.application.protocol",
            "object",
            true,
            "Supply the negotiated close as observed. Order each two-element array by funding key, including the application's parties.",
        ),
        field(
            "bitcoin.closing.application.protocol.network",
            "string",
            true,
            "Network of the closing transaction: bitcoin, testnet, testnet4, signet or regtest.",
        ),
        field(
            "bitcoin.closing.application.protocol.funding_outpoint",
            OUTPOINT,
            true,
            "The funding output the cooperative close spends.",
        ),
        field(
            "bitcoin.closing.application.protocol.funding_keys",
            "array",
            true,
            "Two distinct compressed funding public keys in protocol order.",
        ),
        field(
            "bitcoin.closing.application.protocol.final_balances_msat",
            "array",
            true,
            "Two unsigned final balances in millisatoshis before close fees.",
        ),
        field(
            "bitcoin.closing.application.protocol.scripts",
            "array",
            true,
            "Two agreed destination scripts, each encoded as script bytes in hex.",
        ),
        field(
            "bitcoin.closing.application.protocol.fee_sat",
            "unsigned integer",
            true,
            "The negotiated close fee in satoshis.",
        ),
        field(
            "bitcoin.closing.application.protocol.protocol",
            "object",
            true,
            r#"For legacy closing_signed terms use {"kind":"legacy","value":{"funder":"first","dust_limits_sat":[546,546]}} with the two actual dust limits in satoshis. For option_simple_close use {"kind":"simple","value":{"closer":"second"}}. first and second select the corresponding funding key."#,
        ),
        field(
            "bitcoin.closing.application.protocol.shutdown_anysegwit",
            "boolean",
            true,
            "Whether the two parties negotiated shutdown-any-segwit.",
        ),
        field(
            "bitcoin.closing.application.protocol.settled",
            "boolean",
            true,
            "Whether all protocol obligations had settled at close.",
        ),
        field(
            "bitcoin.closing.application.protocol.evidence",
            "array",
            true,
            "Three distinct {source, record} references, in funding, state and negotiation order. The funding entry must equal application.funding_transaction.",
        ),
        field(
            "bitcoin.closing.support",
            "array",
            false,
            "Supply each policy-owned record referenced by state, negotiation or party evidence exactly once. Omission defaults to an empty list. Up to four records and 512 KiB of payload bytes across them.",
        ),
        field(
            "bitcoin.closing.support[].evidence",
            EVIDENCE,
            true,
            "Use source clams-policy:<connection-uuid> and record closing-support:<name>. The name is 1 to 96 ASCII letters, digits, dots, underscores or hyphens.",
        ),
        field("bitcoin.closing.support[].payload", "object", true, PAYLOAD),
    ]
}
