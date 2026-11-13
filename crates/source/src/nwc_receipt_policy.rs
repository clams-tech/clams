#![doc = "NWC incoming receipt treatment."]

use serde::{Deserialize, Serialize};

#[doc = "Explicit treatment of the NWC `fees_paid` routing-fee field."]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RoutingFeeTreatment {
    #[doc = "The reported routing fee is not a debit from the recipient receipt."]
    NotRecipientDebit,
}

#[doc = "One exact authority for an incoming NWC receipt, keyed by the wallet service's transaction id."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NwcReceiptPolicyEntry {
    #[doc = "The wallet service's transaction id."]
    pub transaction_id: String,
    #[doc = "Amount the payer sent, in millisatoshis."]
    pub gross_msat: u64,
    #[doc = "Amount credited to the wallet, in millisatoshis."]
    pub net_msat: u64,
    #[doc = "Liquidity fee the recipient's service kept, in millisatoshis."]
    pub recipient_liquidity_fee_msat: u64,
    #[doc = "Independent reference for the amounts."]
    pub evidence: String,
    #[doc = "How the reported routing fee is treated."]
    pub routing_fee_treatment: RoutingFeeTreatment,
}
