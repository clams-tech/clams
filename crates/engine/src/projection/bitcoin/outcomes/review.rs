#![doc = r" Stable, non-secret names for the routing blockers that hold a transaction for review."]

use crate::projection::issue_detail::RoutingReview;
use clams_bitcoin::{EvidenceRef, archive::ArchiveEvidence};
use clams_core::transaction::{MissingChannelEvidence, TransactionReview};

fn archive_evidence(reference: &EvidenceRef) -> ArchiveEvidence {
    ArchiveEvidence {
        source: reference.source().to_string(),
        record: reference.record().to_owned(),
    }
}

pub(super) fn routing_review(review: &TransactionReview) -> RoutingReview {
    match review {
        TransactionReview::LimitExceeded { limit, maximum } => RoutingReview::LimitExceeded {
            limit: (*limit).to_owned(),
            maximum: *maximum,
        },
        TransactionReview::EmptyGroup => RoutingReview::EmptyGroup,
        TransactionReview::ScopeMismatch => RoutingReview::ScopeMismatch,
        TransactionReview::UnmappedSource(evidence) => RoutingReview::UnmappedSource {
            evidence: archive_evidence(evidence),
        },
        TransactionReview::DifferentTransaction(evidence) => RoutingReview::DifferentTransaction {
            evidence: archive_evidence(evidence),
        },
        TransactionReview::DifferentTransactionBytes => RoutingReview::DifferentTransactionBytes,
        TransactionReview::ReusedEvidence(evidence) => RoutingReview::ReusedEvidence {
            evidence: archive_evidence(evidence),
        },
        TransactionReview::MalformedNative(evidence) => RoutingReview::MalformedNative {
            evidence: archive_evidence(evidence),
        },
        TransactionReview::IncompleteChannelIndex => RoutingReview::IncompleteChannelIndex,
        TransactionReview::FundingOutputMismatch(outpoint) => {
            RoutingReview::FundingOutputMismatch {
                outpoint: outpoint.to_string(),
            }
        }
        TransactionReview::ClosingAnchorWithoutFundingSpend(outpoint) => {
            RoutingReview::ClosingAnchorWithoutFundingSpend {
                outpoint: outpoint.to_string(),
            }
        }
        TransactionReview::ConflictingChannelRecords(outpoint) => {
            RoutingReview::ConflictingChannelRecords {
                outpoint: outpoint.to_string(),
            }
        }
        TransactionReview::SpecializedPurpose(purpose) => RoutingReview::SpecializedPurpose {
            purpose: purpose.as_str().to_owned(),
        },
        TransactionReview::MissingChannelEvidence {
            funding_outpoint,
            missing,
        } => RoutingReview::MissingChannelEvidence {
            funding_outpoint: funding_outpoint.to_string(),
            missing: missing_evidence(*missing).to_owned(),
        },
    }
}

const fn missing_evidence(missing: MissingChannelEvidence) -> &'static str {
    match missing {
        MissingChannelEvidence::FundingKeys => "funding_keys",
        MissingChannelEvidence::EstablishmentTerms => "establishment_terms",
        MissingChannelEvidence::ExactOpeningPush => "exact_opening_push",
        MissingChannelEvidence::FinalChannelState => "final_channel_state",
        MissingChannelEvidence::ClosingNegotiation => "closing_negotiation",
        MissingChannelEvidence::SupportedCloseInterpretation => "supported_close_interpretation",
        MissingChannelEvidence::SupportedDescendantInterpretation => {
            "supported_descendant_interpretation"
        }
    }
}
