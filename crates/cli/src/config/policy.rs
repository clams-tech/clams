#![doc = "Explains structured accounting choices, issue remedies and asset references."]

mod channel;

use super::reference::{Field, Reference, field, reference};
use crate::storage::CliResult;
use serde_json::{Value, json};

pub(super) fn asset() -> Reference {
    reference(
        "Supply one reference to identify an asset in an external system. Choose one variant per object. --reference is the primary identity. Repeat --alias for alternate identities. Updating aliases replaces the whole list.",
        vec![
            field(
                "Fiat.code",
                "string",
                true,
                "For a Fiat reference, give the canonical currency code, such as AUD.",
            ),
            field(
                "Native.network",
                "string",
                true,
                "For a Native reference, give the network that issues the native asset.",
            ),
            field(
                "Native.symbol",
                "string",
                true,
                "The native asset symbol on that network.",
            ),
            field(
                "Token.network",
                "string",
                true,
                "For a Token reference, give the network on which the token exists.",
            ),
            field(
                "Token.identity",
                "string",
                true,
                "The token identifier on that network. Use it to distinguish tokens sharing a display symbol.",
            ),
        ],
        json!({"Token":{"network":"<network>","identity":"<token-id>"}}),
    )
}

pub(super) fn issue(input: Option<&str>) -> CliResult<Reference> {
    Ok(match input {
        Some("spend-set") => reference(
            "Use --spend-set for a known set of candidate spends of the issue's input. Copy the outpoint from the issue.",
            spend_fields(),
            json!({"outpoint":{"txid":"<txid>","vout":0},"complete":true,"candidates":[]}),
        ),
        Some("allocation") => reference(
            "Use --allocation to split value for a collaborative transaction. Copy the transaction and participating connection identities from the issue and retained evidence.",
            allocation_fields(),
            json!({"wallets":{"<connection-uuid>":{"received_sats":0,"paid_sats":9,"fee_sats":1,"burn_sats":0}},"outside":{"received_sats":9,"paid_sats":0,"fee_sats":0,"burn_sats":0}}),
        ),
        None => reference(
            "Run clams-cli journals issues get --issue ID for the remedies this issue accepts. For file fields or an editable example, run clams-cli config journals issues resolve --input spend-set or --input allocation.",
            Vec::new(),
            Value::Null,
        ),
        Some(_) => return Err("select --input spend-set or --input allocation".into()),
    })
}

fn allocation_fields() -> Vec<Field> {
    vec![
        field(
            "wallets",
            "object",
            true,
            "Map each participating wallet's connection UUID to its share. Each share requires received_sats, paid_sats, fee_sats and burn_sats, all unsigned integer satoshis. They record external principal received, principal paid, miner fee and unspendable value respectively.",
        ),
        field(
            "outside",
            "object",
            true,
            "Combined external participants' share, with the same four required amounts as a wallet.",
        ),
        field(
            "internal",
            "array",
            false,
            "Each internal transfer requires from and to (wallet connection UUIDs) and amount_sats (unsigned satoshis). Omit when there are no transfers between owned wallets.",
        ),
        field(
            "prevouts",
            "object",
            false,
            "Map txid:vout to unsigned satoshis for unavailable external input amounts. Ownership comes from separate ownership assertions.",
        ),
    ]
}

fn spend_fields() -> Vec<Field> {
    vec![
        field(
            "outpoint",
            "object",
            true,
            "The output being spent. Supply txid (canonical transaction ID) and vout (zero-based output index).",
        ),
        field(
            "complete",
            "boolean",
            true,
            "Use true only when the listed candidates cover every spend of this outpoint.",
        ),
        field(
            "candidates",
            "array",
            true,
            "Each candidate requires txid and evidence, an object with source and record identifying the observation that supports it. An empty array lists no candidates.",
        ),
    ]
}

pub(super) fn connection() -> Reference {
    let mut fields = vec![
        field(
            "unknown_counterparties",
            "object",
            false,
            "All connections. Optional receipts and sends are UUIDs of active income and expense accounts respectively. Use chart account list to choose them. Omitted sides keep the standard uncategorized accounts.",
        ),
        field(
            "lightning_profitability",
            "object",
            false,
            "Lightning connections. fees maps an activity name to operating, ordinary_payment or out_of_scope. capital accepts owned_operating_capital or outside_operating_capital to describe who benefits from the deployed capital.",
        ),
        field(
            "bitcoin",
            "object",
            false,
            "Address, xpub and descriptor wallets. Supply known ownership, purpose and channel facts to resolve accounting questions.",
        ),
        field(
            "bitcoin.ownership",
            "array",
            false,
            "Each assertion requires owned (boolean) and target, either {\"OutPoint\":{\"txid\":\"<txid>\",\"vout\":0}} or {\"Script\":\"<lowercase-hex>\"}. Use to state ownership of an exact output or script.",
        ),
        field(
            "bitcoin.purposes",
            "array",
            false,
            "Each entry requires txid, target (Input with txid/vout or Output with an index), and purpose: Ordinary, Unknown, Burn, ChannelFunding, ChannelClaim, ChannelHtlc or ChannelAnchor.",
        ),
        field(
            "bitcoin.spend_sets",
            "array",
            false,
            "Each item describes spends of one outpoint. Run clams-cli config journals issues resolve --input spend-set for fields and an example.",
        ),
        field(
            "bitcoin.allocations",
            "object",
            false,
            "Map a canonical transaction ID to value shares. Run clams-cli config journals issues resolve --input allocation for fields and an example.",
        ),
        field(
            "bitcoin.channel_coverage_complete",
            "boolean",
            false,
            "Defaults to false. Set true when the connection's historical channel index covers every relevant channel.",
        ),
        field(
            "bitcoin.funding",
            "object",
            false,
            "Supply channel-funding evidence for one transaction. Requires txid, evidence, original, observed_transaction, protocol, channels and fees. claims defaults to an empty list. active_spend optionally identifies the independently confirmed candidate.",
        ),
        field(
            "bitcoin.closing",
            "object",
            false,
            "Supply a cooperative-close application and optional support array. application includes txid, evidence, original, observed_transaction, funding_transaction, protocol and parties. Each support entry includes evidence and payload.",
        ),
        field(
            "liquid",
            "object",
            false,
            "Liquid descriptor wallets. Bind pegs to Bitcoin outputs and Liquid tokens to registered ledger assets.",
        ),
        field(
            "liquid.pegs",
            "array",
            false,
            "Each peg requires liquid_txid, endpoint ({\"input\":0} for a peg-in or {\"output\":0} for a peg-out), bitcoin_network and bitcoin_outpoint as txid:vout.",
        ),
        field(
            "liquid.asset_bindings",
            "array",
            false,
            "Each binding requires network (Liquid genesis hash), liquid_asset (native asset ID) and ledger_asset (registered asset UUID). Omit to use registered native token references.",
        ),
    ];
    fields.extend(nwc_receipts());
    fields.extend(channel::fields());
    reference(
        "Setting a policy replaces all saved choices for the connection. An omitted section returns to its defaults. An empty object clears every choice. Read the current policy with connection policy get before editing it. Run journals process to apply your saved choices.",
        fields,
        json!({"unknown_counterparties":{"receipts":"<income-account-uuid>"}}),
    )
}

fn nwc_receipts() -> Vec<Field> {
    vec![
        field(
            "nwc_receipts",
            "array",
            false,
            "NWC only. Use one entry per incoming transaction for which you have independent evidence of the payer's gross payment and the amount credited.",
        ),
        field(
            "nwc_receipts[].transaction_id",
            "string",
            true,
            "Wallet service transaction ID for this receipt.",
        ),
        field(
            "nwc_receipts[].gross_msat",
            "integer",
            true,
            "Total amount sent by the payer, in millisatoshis.",
        ),
        field(
            "nwc_receipts[].net_msat",
            "integer",
            true,
            "Amount credited to the recipient, in millisatoshis.",
        ),
        field(
            "nwc_receipts[].recipient_liquidity_fee_msat",
            "integer",
            true,
            "Liquidity fee retained by the recipient's service, in millisatoshis.",
        ),
        field(
            "nwc_receipts[].evidence",
            "string",
            true,
            "Independent reference supporting the gross amount, net amount and fee.",
        ),
        field(
            "nwc_receipts[].routing_fee_treatment",
            "string",
            true,
            "Use not_recipient_debit for a reported routing fee that the recipient did not pay.",
        ),
    ]
}
