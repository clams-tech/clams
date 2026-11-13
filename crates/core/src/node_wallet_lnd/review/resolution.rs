#![doc = "Review reasons for LND resolutions."]
use bitcoin::OutPoint;

#[doc = r" Why one resolution LND reports for a close stays in review."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LndResolutionReview {
    #[doc = r" A resolution's outcome or position is not supported."]
    Unsupported {
        #[doc = r" Resolved output."]
        outpoint: OutPoint,
    },
    #[doc = r" LND abandoned an HTLC output, so BOLT 5 names no owner for it."]
    HtlcOutcomeUnresolved {
        #[doc = r" Resolved output."]
        outpoint: OutPoint,
    },
    #[doc = r" LND abandoned this side's commitment output, or left it unclaimed"]
    #[doc = r" without a proven wallet sweep."]
    CommitOutcomeUnresolved {
        #[doc = r" Resolved output."]
        outpoint: OutPoint,
    },
    #[doc = r" A remote force close reports a second-stage HTLC transaction, which BOLT 5"]
    #[doc = r" gives only the commitment's holder."]
    RemoteFirstStageReported {
        #[doc = r" Resolved output."]
        outpoint: OutPoint,
    },
    #[doc = r" A resolution names a wallet output."]
    PaysWallet {
        #[doc = r" Output index."]
        vout: u32,
    },
}

impl LndResolutionReview {
    #[doc = r" Stable issue code."]
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Unsupported { .. } => "resolution_unsupported",
            Self::HtlcOutcomeUnresolved { .. } => "htlc_outcome_unresolved",
            Self::CommitOutcomeUnresolved { .. } => "commit_outcome_unresolved",
            Self::RemoteFirstStageReported { .. } => "remote_first_stage_reported",
            Self::PaysWallet { .. } => "resolution_pays_wallet",
        }
    }
}
