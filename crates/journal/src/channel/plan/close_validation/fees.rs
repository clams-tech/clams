#![doc = "Validation of close fee facts."]
use super::{ChannelClose, ChannelReviewReason, CloseAllocation, CloseKind};

#[doc = r" The negotiated fee is charged only to the protocol payer's side."]
pub(super) fn validate(close: &ChannelClose) -> Option<ChannelReviewReason> {
    let payer = match close.kind {
        CloseKind::CooperativeLegacy { funder }
        | CloseKind::Commitment { funder, .. }
        | CloseKind::RevokedCommitment { funder, .. } => funder,
        CloseKind::CooperativeSimple { closer } => closer,
    };
    for party in &close.parties {
        let charged = party.allocations.iter().any(
            |allocation| matches!(allocation, CloseAllocation::MinerFee { amount_sats } if *amount_sats > 0),
        );
        if charged && party.side != payer {
            return Some(ChannelReviewReason::UnexpectedRole {
                location: "close negotiated fee charged to non-payer side".to_owned(),
            });
        }
    }
    None
}
