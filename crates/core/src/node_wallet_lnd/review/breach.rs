#![doc = "Review reasons for LND breach closes."]
#[doc = r" Why an LND breach close stays in review."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LndBreachReview {
    #[doc = r" A breach of a channel this side opened: its commitment fee share is not"]
    #[doc = r" reported, so its channel balance cannot be established."]
    OpenerUnsupported,
    #[doc = r" An output of the peer's revoked commitment is neither paid to the"]
    #[doc = r" wallet, taken by a retained wallet transaction, nor an anchor."]
    OutputUnswept {
        #[doc = r" Output index."]
        vout: u32,
    },
    #[doc = r" The peer's revoked commitment carries HTLC outputs: LND's settled"]
    #[doc = r" balance omits in-flight HTLCs, so value this side owns in them cannot be"]
    #[doc = r" told apart from penalty income."]
    HtlcUnsupported,
    #[doc = r" LND reports no settled balance for the breach close, so no channel"]
    #[doc = r" balance can be released."]
    SettledBalanceUnreported,
}

impl LndBreachReview {
    #[doc = r" Stable issue code."]
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::OpenerUnsupported => "breach_opener_unsupported",
            Self::OutputUnswept { .. } => "breach_output_unswept",
            Self::HtlcUnsupported => "breach_htlc_unsupported",
            Self::SettledBalanceUnreported => "breach_settled_balance_unreported",
        }
    }
}
