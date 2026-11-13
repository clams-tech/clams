#![doc = "Accounting facts shared by Liquid transaction planning paths."]
use super::{LiquidConfirmation, LiquidOwnership, OutputValue};

#[doc = "Exact acquired Liquid facts for deterministic accounting without viewing keys."]
#[derive(Debug)]
pub struct LiquidPlanningFacts {
    #[doc = "Liquid network genesis identity."]
    pub network: elements::BlockHash,
    #[doc = "Source transaction identity."]
    pub txid: elements::Txid,
    #[doc = "Provider confirmation coordinates."]
    pub confirmation: Option<LiquidConfirmation>,
    #[doc = "Native inputs in transaction order."]
    pub inputs: Vec<LiquidPlanningInput>,
    #[doc = "Native outputs in transaction order."]
    pub outputs: Vec<LiquidPlanningOutput>,
}

#[derive(Debug)]
#[doc = "An acquired previous output and native input classifications."]
pub struct LiquidPlanningInput {
    #[doc = "Native input index."]
    pub vin: u32,
    #[doc = "Previous output spent by this input."]
    pub outpoint: elements::OutPoint,
    #[doc = "Ownership within the configured book."]
    pub ownership: LiquidOwnership,
    #[doc = "Exact acquired asset and amount, absent when unavailable."]
    pub value: Option<OutputValue>,
    #[doc = "Acquired issuance quantities in native order."]
    pub issued: Vec<Option<OutputValue>>,
    #[doc = "Whether this input issues an asset."]
    pub has_issuance: bool,
    #[doc = "Whether this input is a peg-in."]
    pub pegin: bool,
}

#[derive(Debug)]
#[doc = "An acquired output value and native output classifications."]
pub struct LiquidPlanningOutput {
    #[doc = "Native output index."]
    pub vout: u32,
    #[doc = "Ownership within the configured book."]
    pub ownership: LiquidOwnership,
    #[doc = "Exact acquired asset and amount, absent when unavailable."]
    pub value: Option<OutputValue>,
    #[doc = "Whether the native output is a fee."]
    pub fee: bool,
    #[doc = "Whether the native output burns value."]
    pub burn: bool,
    #[doc = "Whether the native output is a peg-out."]
    pub pegout: bool,
}
