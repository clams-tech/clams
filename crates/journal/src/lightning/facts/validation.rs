#![doc = "Amount and lineage validation errors and checks for Lightning facts."]
use super::{
    BTreeSet, BitcoinAmount, ConnectionId, Error, HtlcLineage, MILLISATS_PER_SAT, Network,
};
use clams_ledger::JournalId;

#[doc = r" A monetary or lineage failure in normalized settled Lightning facts."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum LightningFactsError {
    #[doc = r" A payment has no principal."]
    #[error("settled payment principal must be positive")]
    ZeroPaymentPrincipal,
    #[doc = r" Payment principal exceeds Bitcoin's cap."]
    #[error("payment principal exceeds Bitcoin's monetary maximum")]
    PaymentPrincipalExceedsMaximum {
        #[doc = r" Supplied principal."]
        principal_msats: u64,
        #[doc = r" Maximum valid millisatoshi amount."]
        maximum_msats: u64,
    },
    #[doc = r" Payment fee exceeds Bitcoin's cap."]
    #[error("payment fee exceeds Bitcoin's monetary maximum")]
    PaymentFeeExceedsMaximum {
        #[doc = r" Supplied fee."]
        fee_msats: u64,
        #[doc = r" Maximum valid millisatoshi amount."]
        maximum_msats: u64,
    },
    #[doc = r" Principal plus fee overflowed `u64`."]
    #[error("payment principal plus fee overflows u64")]
    PaymentTotalOverflow,
    #[doc = r" Principal plus fee exceeds Bitcoin's cap."]
    #[error("payment total exceeds Bitcoin's monetary maximum")]
    PaymentTotalExceedsMaximum {
        #[doc = r" Supplied principal plus fee."]
        total_msats: u64,
        #[doc = r" Maximum valid millisatoshi amount."]
        maximum_msats: u64,
    },
    #[doc = r" An invoice has no gross value."]
    #[error("settled invoice gross amount must be positive")]
    ZeroInvoiceGross,
    #[doc = r" A fixed invoice requested zero."]
    #[error("invoice requested amount must be positive when supplied")]
    ZeroInvoiceRequested,
    #[doc = r" Gross invoice value exceeds Bitcoin's cap."]
    #[error("invoice gross exceeds Bitcoin's monetary maximum")]
    InvoiceGrossExceedsMaximum {
        #[doc = r" Supplied gross settlement."]
        gross_msats: u64,
        #[doc = r" Maximum valid millisatoshi amount."]
        maximum_msats: u64,
    },
    #[doc = r" Net invoice value exceeds Bitcoin's cap."]
    #[error("invoice net exceeds Bitcoin's monetary maximum")]
    InvoiceNetExceedsMaximum {
        #[doc = r" Supplied net receipt."]
        net_msats: u64,
        #[doc = r" Maximum valid millisatoshi amount."]
        maximum_msats: u64,
    },
    #[doc = r" Requested invoice value exceeds Bitcoin's cap."]
    #[error("invoice requested amount exceeds Bitcoin's monetary maximum")]
    InvoiceRequestedExceedsMaximum {
        #[doc = r" Supplied requested amount."]
        requested_msats: u64,
        #[doc = r" Maximum valid millisatoshi amount."]
        maximum_msats: u64,
    },
    #[doc = r" Recipient liquidity fee exceeds Bitcoin's cap."]
    #[error("liquidity fee exceeds Bitcoin's monetary maximum")]
    LiquidityFeeExceedsMaximum {
        #[doc = r" Supplied liquidity fee."]
        liquidity_fee_msats: u64,
        #[doc = r" Maximum valid millisatoshi amount."]
        maximum_msats: u64,
    },
    #[doc = r" Net plus fee overflowed `u64`."]
    #[error("invoice net plus liquidity fee overflows u64")]
    InvoiceGrossCompositionOverflow,
    #[doc = r" Net cash plus explicit fee exceeds gross settlement."]
    #[error("invoice net cash plus liquidity fee exceeds gross settlement")]
    InvoiceDeductionsExceedGross,
    #[doc = r" An internal routing fee is zero."]
    #[error("internal routing fee must be positive")]
    ZeroInternalRoutingFee,
    #[doc = r" An internal routing fee exceeds Bitcoin's cap."]
    #[error("internal routing fee exceeds Bitcoin's monetary maximum")]
    InternalRoutingFeeExceedsMaximum {
        #[doc = r" Supplied internal routing fee."]
        amount_msats: u64,
        #[doc = r" Maximum valid millisatoshi amount."]
        maximum_msats: u64,
    },
    #[doc = r" A payment references one forward twice."]
    #[error("a payment must not reference the same internal forward more than once")]
    DuplicateInternalRoutingReference,
    #[doc = r" Summing internal routing fees overflowed."]
    #[error("internal routing fee total overflows u64")]
    InternalRoutingFeeTotalOverflow,
    #[doc = r" Internal routing fees exceed the complete payment fee."]
    #[error("internal routing fees exceed the payment fee")]
    InternalRoutingFeeExceedsPaymentFee,
    #[doc = r" A forward has no incoming value."]
    #[error("settled forward incoming amount must be positive")]
    ZeroForwardIncoming,
    #[doc = r" A forward has no outgoing value."]
    #[error("settled forward outgoing amount must be positive")]
    ZeroForwardOutgoing,
    #[doc = r" Forward incoming value exceeds Bitcoin's cap."]
    #[error("forward incoming exceeds Bitcoin's monetary maximum")]
    ForwardIncomingExceedsMaximum {
        #[doc = r" Supplied gross incoming value."]
        incoming_msats: u64,
        #[doc = r" Maximum valid millisatoshi amount."]
        maximum_msats: u64,
    },
    #[doc = r" Forward outgoing value exceeds Bitcoin's cap."]
    #[error("forward outgoing exceeds Bitcoin's monetary maximum")]
    ForwardOutgoingExceedsMaximum {
        #[doc = r" Supplied gross outgoing value."]
        outgoing_msats: u64,
        #[doc = r" Maximum valid millisatoshi amount."]
        maximum_msats: u64,
    },
    #[doc = r" A forward sends more than it received."]
    #[error("forward outgoing exceeds incoming")]
    ForwardOutgoingExceedsIncoming,
    #[doc = r" Complete HTLC lineage repeats one channel-local identity."]
    #[error("HTLC lineage contains a duplicate channel and HTLC id")]
    DuplicateHtlcLineage,
    #[doc = r" Summing HTLC parts overflowed."]
    #[error("HTLC part total overflows u64")]
    HtlcPartTotalOverflow,
    #[doc = r" Payment parts do not reproduce the aggregate."]
    #[error("payment HTLC totals differ from declared principal or fee")]
    PaymentHtlcTotalMismatch,
    #[doc = r" Amount-only payment attempts repeat a source-local identity."]
    #[error("payment attempts contain a duplicate source-local ID")]
    DuplicatePaymentAttemptId,
    #[doc = r" Amount-only payment attempts do not reproduce the aggregate."]
    #[error("payment attempt totals differ from declared principal or fee")]
    PaymentAttemptTotalMismatch,
    #[doc = r" Summing amount-only attempts overflowed."]
    #[error("payment attempt total overflows u64")]
    PaymentAttemptTotalOverflow,
    #[doc = r" A payment cannot replace native HTLC lineage with amount-only attempts."]
    #[error("payment HTLC lineage and amount-only attempts cannot be mixed")]
    PaymentPartsAlreadySet,
    #[doc = r" Invoice parts do not reproduce gross, net, or liquidity-fee settlement."]
    #[error("invoice HTLC totals differ from declared gross, net, or liquidity fee")]
    InvoiceHtlcTotalMismatch,
    #[doc = r" A validated source identity could not be composed into a journal identity."]
    #[error("invalid Lightning journal identifier: {0}")]
    JournalId(#[source] clams_ledger::JournalIdError),
}
pub(super) fn source_journal_id(
    network: Network,
    kind: &'static str,
    wallet: ConnectionId,
    source_id: &str,
) -> Result<JournalId, LightningFactsError> {
    let value = format!("lightning:{network}:{kind}:{wallet}:{source_id}");
    JournalId::try_from_text(&value).map_err(LightningFactsError::JournalId)
}
pub(super) fn validate_payment_amounts(
    principal_msats: u64,
    fee_msats: u64,
) -> Result<(), LightningFactsError> {
    validate_positive(principal_msats, LightningFactsError::ZeroPaymentPrincipal)?;
    validate_maximum(principal_msats, |value, maximum_msats| {
        LightningFactsError::PaymentPrincipalExceedsMaximum {
            principal_msats: value,
            maximum_msats,
        }
    })?;
    validate_maximum(fee_msats, |value, maximum_msats| {
        LightningFactsError::PaymentFeeExceedsMaximum {
            fee_msats: value,
            maximum_msats,
        }
    })?;
    let total_msats = principal_msats
        .checked_add(fee_msats)
        .ok_or(LightningFactsError::PaymentTotalOverflow)?;
    let maximum_msats = maximum_msats();
    if total_msats > maximum_msats {
        return Err(LightningFactsError::PaymentTotalExceedsMaximum {
            total_msats,
            maximum_msats,
        });
    }
    Ok(())
}
pub(super) const fn validate_positive(
    value: u64,
    error: LightningFactsError,
) -> Result<(), LightningFactsError> {
    if value == 0 { Err(error) } else { Ok(()) }
}
pub(super) fn validate_maximum(
    value: u64,
    error: impl FnOnce(u64, u64) -> LightningFactsError,
) -> Result<(), LightningFactsError> {
    let maximum_msats = maximum_msats();
    if value > maximum_msats {
        Err(error(value, maximum_msats))
    } else {
        Ok(())
    }
}
pub(super) fn validate_unique_lineage<'a>(
    lineage: impl Iterator<Item = &'a HtlcLineage>,
) -> Result<(), LightningFactsError> {
    let mut unique = BTreeSet::new();
    for value in lineage {
        if !unique.insert(value) {
            return Err(LightningFactsError::DuplicateHtlcLineage);
        }
    }
    Ok(())
}
pub(super) fn checked_sum(
    mut values: impl Iterator<Item = u64>,
    overflow: LightningFactsError,
) -> Result<u64, LightningFactsError> {
    values.try_fold(0_u64, |total, value| {
        total.checked_add(value).ok_or(overflow)
    })
}
pub(super) fn maximum_msats() -> u64 {
    BitcoinAmount::MAX_MONEY
        .to_sat()
        .saturating_mul(MILLISATS_PER_SAT)
}
