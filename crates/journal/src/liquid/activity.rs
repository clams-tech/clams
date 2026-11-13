#![doc = "Liquid activity kinds produced by Liquid transaction planning."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[doc = r" A Liquid activity established by Liquid planning."]
pub(crate) enum LiquidActivity {
    #[doc = "Native peg-in or peg-out activity."]
    Peg,
    #[doc = r" A proven Liquid asset receipt."]
    Receive,
    #[doc = r" A proven Liquid asset payment."]
    Send,
    #[doc = r" A transfer between owned Liquid wallets."]
    Transfer,
    #[doc = r" A consolidation within one Liquid wallet."]
    Consolidation,
    #[doc = r" A verified Liquid asset issuance or reissuance."]
    Issuance,
}

impl From<LiquidActivity> for crate::ActivityKind {
    fn from(activity: LiquidActivity) -> Self {
        match activity {
            LiquidActivity::Peg => Self::Liquid(crate::LiquidActivityKind::Peg),
            LiquidActivity::Receive => Self::Liquid(crate::LiquidActivityKind::Receive),
            LiquidActivity::Send => Self::Liquid(crate::LiquidActivityKind::Send),
            LiquidActivity::Transfer => Self::Liquid(crate::LiquidActivityKind::Transfer),
            LiquidActivity::Consolidation => Self::Liquid(crate::LiquidActivityKind::Consolidation),
            LiquidActivity::Issuance => Self::Liquid(crate::LiquidActivityKind::Issuance),
        }
    }
}
