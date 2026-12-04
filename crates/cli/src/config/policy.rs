#![doc = "Explains structured accounting choices, issue remedies and asset references."]

mod channel;

use super::reference::{Field, Reference, choice, conditional, field, optional_choice, reference};
use crate::storage::CliResult;
use serde_json::{Value, json};

pub(super) fn asset() -> Reference {
    reference(
        "Supply one reference to identify an asset in an external system. Choose one variant per object. --reference is the primary identity. Repeat --alias for alternate identities. Updating aliases replaces the whole list.",
        vec![
            conditional(
                "Fiat.code",
                "string",
                "using the Fiat variant",
                "For a Fiat reference, give the canonical currency code, such as AUD.",
            ),
            conditional(
                "Native.network",
                "string",
                "using the Native variant",
                "For a Native reference, give the network that issues the native asset.",
            ),
            conditional(
                "Native.symbol",
                "string",
                "using the Native variant",
                "The native asset symbol on that network.",
            ),
            conditional(
                "Token.network",
                "string",
                "using the Token variant",
                "For a Token reference, give the network on which the token exists.",
            ),
            conditional(
                "Token.identity",
                "string",
                "using the Token variant",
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
            "Run clams journals issues get ID for the remedies this issue accepts. For file fields or an editable example, run clams config journals issues resolve --input spend-set or --input allocation.",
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
            "All connections. Optional receipts and sends are UUIDs of active income and expense accounts respectively. Use chart list to choose them. Omitted sides keep the standard uncategorized accounts.",
        ),
        field(
            "unknown_counterparties.receipts",
            "UUID",
            false,
            "Active income account UUID receiving inflows from unknown counterparties.",
        ),
        field(
            "unknown_counterparties.sends",
            "UUID",
            false,
            "Active expense account UUID receiving outflows to unknown counterparties.",
        ),
        field(
            "lightning_profitability",
            "object",
            false,
            "Lightning connections (Core Lightning, LND, NWC, Phoenixd). Configures operating-profit fee attribution and beneficial capital.",
        ),
        field(
            "lightning_profitability.fees",
            "object",
            false,
            "Map Lightning or channel activity names to fee treatments. Valid activity names: lightning.receive, lightning.send, lightning.transfer, lightning.rebalance, lightning.forward, channel.open, channel.push, channel.splice, channel.close, channel.htlc_resolution, channel.sweep, channel.anchor, channel.penalty, channel.penalty_loss, channel.rounding.",
        ),
        optional_choice(
            "lightning_profitability.fees.*",
            &["operating", "ordinary_payment", "out_of_scope"],
            "Fee treatment for the named Lightning or channel activity.",
        ),
        optional_choice(
            "lightning_profitability.capital",
            &["owned_operating_capital", "outside_operating_capital"],
            "Beneficial ownership of the deployed Lightning capital.",
        ),
    ];
    fields.extend(bitcoin_fields());
    fields.extend(liquid_fields());
    fields.extend(nwc_receipts());
    fields.extend(channel::fields());
    reference(
        "Setting a policy replaces all saved choices for the connection. An omitted section returns to its defaults. An empty object clears every choice. Read the current policy with connection policy get before editing it. Run journals process to apply your saved choices.",
        fields,
        json!({"unknown_counterparties":{"receipts":"<income-account-uuid>"}}),
    )
}

fn bitcoin_fields() -> Vec<Field> {
    vec![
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
            "Ownership assertions for exact outputs or scripts.",
        ),
        field(
            "bitcoin.ownership[].owned",
            "boolean",
            true,
            "Whether the referenced output or script is owned by this wallet.",
        ),
        field(
            "bitcoin.ownership[].target",
            "object",
            true,
            r#"Either {"OutPoint":{"txid":"<txid>","vout":0}} or {"Script":"<lowercase-hex>"}."#,
        ),
        field(
            "bitcoin.purposes",
            "array",
            false,
            "Economic purpose assertions for transaction inputs or outputs.",
        ),
        field(
            "bitcoin.purposes[].txid",
            "string",
            true,
            "Canonical lowercase Bitcoin transaction ID.",
        ),
        field(
            "bitcoin.purposes[].target",
            "object",
            true,
            r#"Either {"Input":{"txid":"<txid>","vout":0}} or {"Output":0}."#,
        ),
        choice(
            "bitcoin.purposes[].purpose",
            &[
                "Ordinary",
                "Unknown",
                "Burn",
                "ChannelFunding",
                "ChannelClaim",
                "ChannelHtlc",
                "ChannelAnchor",
            ],
            "Economic purpose of the referenced input or output.",
        ),
        field(
            "bitcoin.spend_sets",
            "array",
            false,
            "Each item describes spends of one outpoint. Run clams config journals issues resolve --input spend-set for fields and an example.",
        ),
        field(
            "bitcoin.allocations",
            "object",
            false,
            "Map a canonical transaction ID to value shares. Run clams config journals issues resolve --input allocation for fields and an example.",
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
    ]
}

fn liquid_fields() -> Vec<Field> {
    vec![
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
            "Explicit bindings between Liquid peg endpoints and Bitcoin outpoints.",
        ),
        field(
            "liquid.pegs[].liquid_txid",
            "string",
            true,
            "Canonical lowercase Liquid transaction ID.",
        ),
        field(
            "liquid.pegs[].endpoint",
            "object",
            true,
            r#"Either {"input":0} for a peg-in or {"output":0} for a peg-out."#,
        ),
        choice(
            "liquid.pegs[].bitcoin_network",
            &["bitcoin", "testnet", "testnet4", "signet", "regtest"],
            "Bitcoin network of the paired peg outpoint.",
        ),
        field(
            "liquid.pegs[].bitcoin_outpoint",
            "string",
            true,
            "Canonical lowercase Bitcoin outpoint as txid:vout.",
        ),
        field(
            "liquid.asset_bindings",
            "array",
            false,
            "Explicit mappings from native Liquid assets to registered ledger asset UUIDs. Omit to use registered native token references.",
        ),
        field(
            "liquid.asset_bindings[].network",
            "string",
            true,
            "Canonical lowercase Liquid genesis block hash.",
        ),
        field(
            "liquid.asset_bindings[].liquid_asset",
            "string",
            true,
            "Canonical lowercase native Liquid asset ID.",
        ),
        field(
            "liquid.asset_bindings[].ledger_asset",
            "UUID",
            true,
            "Registered Clams asset UUID from asset list.",
        ),
    ]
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
        choice(
            "nwc_receipts[].routing_fee_treatment",
            &["not_recipient_debit"],
            "Use not_recipient_debit for a reported routing fee that the recipient did not pay.",
        ),
    ]
}
