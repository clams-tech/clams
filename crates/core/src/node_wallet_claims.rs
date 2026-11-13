#![doc = r" Force-close claims shared by node-wallet lifecycle decisions."]
use bitcoin::OutPoint;

#[doc = r" Channel claims a planned journal creates and spends, at exact output value."]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NodeWalletClaims {
    #[doc = r" Outputs of this transaction a later spend must claim."]
    pub recognized: Vec<(OutPoint, u64)>,
    #[doc = r" Previously recognized claims this transaction spends."]
    pub consumed: Vec<(OutPoint, u64)>,
}
