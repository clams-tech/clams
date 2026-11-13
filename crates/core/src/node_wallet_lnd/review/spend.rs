#![doc = "Review reasons for LND claim spends."]
use bitcoin::OutPoint;

#[doc = r" Why a wallet transaction spending LND close resolutions stays in review."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LndSpendReview {
    #[doc = r" An input is neither a claim, an anchor nor a wallet output."]
    InputUnexplained {
        #[doc = r" Input index."]
        index: usize,
    },
    #[doc = r" An output is not paid to the wallet."]
    OutputUnexplained {
        #[doc = r" Output index."]
        vout: u32,
    },
    #[doc = r" LND does not name this transaction sweeping this claim."]
    SweepConflict {
        #[doc = r" Claimed output."]
        outpoint: OutPoint,
    },
    #[doc = r" A second-stage input lacks its paired continuation at the HTLC's value."]
    SecondStageUnproven {
        #[doc = r" Input index, and the index of its paired output."]
        index: u32,
    },
    #[doc = r" A second-stage continuation is not named by exactly one terminal"]
    #[doc = r" report of the same HTLC."]
    SecondStageUnpaired {
        #[doc = r" Input index, and the index of its paired output."]
        index: u32,
    },
    #[doc = r" An anchor spend carries no wallet inputs to fund its fee."]
    AnchorUnfunded,
    #[doc = r" Owned outputs exceed owned inputs."]
    Unbalanced,
}

impl LndSpendReview {
    #[doc = r" Stable issue code."]
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::InputUnexplained { .. } => "claim_spend_input_unexplained",
            Self::OutputUnexplained { .. } => "claim_spend_output_unexplained",
            Self::SweepConflict { .. } => "claim_spend_sweep_conflict",
            Self::SecondStageUnproven { .. } => "claim_spend_second_stage_unproven",
            Self::SecondStageUnpaired { .. } => "claim_spend_second_stage_unpaired",
            Self::AnchorUnfunded => "anchor_spend_unfunded",
            Self::Unbalanced => "claim_spend_unbalanced",
        }
    }
}
