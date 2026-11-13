#![doc = r" Review-detail text for NWC payment eligibility, rendered from typed issues."]

use clams_source::NwcPaymentIssue;

const fn issue_label(issue: NwcPaymentIssue) -> &'static str {
    match issue {
        NwcPaymentIssue::Incoming => "incoming",
        NwcPaymentIssue::UnsupportedDirection => "unsupported_direction",
        NwcPaymentIssue::NotSettled => "not_settled",
        NwcPaymentIssue::UnsupportedState => "unsupported_state",
        NwcPaymentIssue::UnsupportedPaymentType => "unsupported_payment_type",
        NwcPaymentIssue::ZeroPrincipal => "zero_principal",
        NwcPaymentIssue::PrincipalExceedsMaximum => "principal_exceeds_maximum",
        NwcPaymentIssue::MissingFee => "missing_fee",
        NwcPaymentIssue::FeeExceedsMaximum => "fee_exceeds_maximum",
        NwcPaymentIssue::GrossOverflow => "gross_overflow",
        NwcPaymentIssue::GrossExceedsMaximum => "gross_exceeds_maximum",
        NwcPaymentIssue::MissingSettlementTime => "missing_settlement_time",
        NwcPaymentIssue::InvalidSettlementTime => "invalid_settlement_time",
        NwcPaymentIssue::MissingPaymentHash => "missing_payment_hash",
    }
}

pub(in crate::projection) fn issues_text(issues: &[NwcPaymentIssue]) -> String {
    let labels: Vec<&str> = issues.iter().copied().map(issue_label).collect();
    labels.join(", ")
}
