#![doc = "Review reasons for LND node-wallet lifecycle preparation."]
mod breach;
mod resolution;
mod spend;

pub use breach::LndBreachReview;
pub use resolution::LndResolutionReview;
pub use spend::LndSpendReview;

#[doc = r" Why an LND close or claim spend stays in review."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LndReview {
    #[doc = r" Canceled, abandoned and unknown close types are not planned."]
    CloseTypeUnsupported,
    #[doc = r" A breach close's balance or outputs are not explained."]
    Breach(LndBreachReview),
    #[doc = r" Dual-funded or unknown openers are not planned."]
    OpenerUnsupported,
    #[doc = r" The closing transaction does not spend the channel's funding output."]
    CloseChannelUnknown,
    #[doc = r" A reported resolution is not explained."]
    Resolution(LndResolutionReview),
    #[doc = r" A closing output is neither an anchor, this side's output, a reported"]
    #[doc = r" HTLC nor the single output left for the peer's balance."]
    CommitmentOutputUnexplained {
        #[doc = r" Output index."]
        vout: u32,
    },
    #[doc = r" The archive cannot give the channel's running balance: its row names no short channel"]
    #[doc = r" id, or the archived payments and forwards out of it exceed what it opened with and received."]
    ChannelBalanceUnavailable,
    #[doc = r" More than two unattributed outputs carry the anchor value."]
    AnchorsUnidentified,
    #[doc = r" A wallet transaction spending close resolutions is not explained."]
    Spend(LndSpendReview),
}

impl LndReview {
    #[doc = r" Stable issue code."]
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::CloseTypeUnsupported => "close_type_unsupported",
            Self::Breach(review) => review.code(),
            Self::OpenerUnsupported => "opener_unsupported",
            Self::CloseChannelUnknown => "close_channel_unknown",
            Self::Resolution(review) => review.code(),
            Self::CommitmentOutputUnexplained { .. } => "commitment_output_unexplained",
            Self::ChannelBalanceUnavailable => "channel_balance_unavailable",
            Self::AnchorsUnidentified => "anchors_unidentified",
            Self::Spend(review) => review.code(),
        }
    }
}
