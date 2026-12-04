#![doc = "Channel plan outcome, skip reason, review reason and error types."]
use super::{
    ChannelId, ConnectionId, Error, IdError, JournalPlan, LifecycleFactsError, OutPoint, PartySide,
};

#[doc = r" Result of attempting to plan a channel lifecycle event."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChannelPlanOutcome {
    #[doc = r" One or more independently balanced plans in deterministic order."]
    Planned(Vec<JournalPlan>),
    #[doc = r" The event has no value owned in the supplied accounting scope."]
    Skipped(ChannelSkipReason),
    #[doc = r" Evidence is incomplete, ambiguous, or contradictory."]
    NeedsReview(ChannelReviewReason),
}
#[doc = r" Why a lifecycle event intentionally emitted no journal."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ChannelSkipReason {
    #[doc = r" No channel was supplied to a batch planner."]
    NoChannels,
    #[doc = r" All positively classified value belongs outside the accounting scope."]
    NoOwnedValue,
}
#[doc = r" Evidence that prevents safe automatic lifecycle planning."]
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub enum ChannelReviewReason {
    #[doc = r" The transaction is not confirmed on the active chain."]
    Unconfirmed,
    #[doc = r" The node supplying a node-wallet funding time is not a transaction"]
    #[doc = r" source for the supplied transaction facts."]
    NodeWalletSourceMismatch {
        #[doc = r" Connection whose retained node record supplied the time."]
        #[serde(
            serialize_with = "crate::id_serde::text",
            deserialize_with = "crate::id_serde::connection_id"
        )]
        source: ConnectionId,
    },
    #[doc = r" Node-wallet funding time cannot replace an active-chain confirmation"]
    #[doc = r" already present on the transaction facts."]
    NodeWalletConflictsWithChainConfirmation,
    #[doc = r" An input amount needed for conservation is unavailable."]
    MissingInputAmount {
        #[doc = r" Previous output whose value is unavailable."]
        previous_output: OutPoint,
    },
    #[doc = r" An input role is unresolved."]
    UnknownInputRole {
        #[doc = r" Previous output whose lifecycle role is unresolved."]
        previous_output: OutPoint,
    },
    #[doc = r" An output role is unresolved."]
    UnknownOutputRole {
        #[doc = r" Output index whose lifecycle role is unresolved."]
        vout: u32,
    },
    #[doc = r" A fee payer is unresolved."]
    UnknownFeePayer {
        #[doc = r" Position of the allocation with no proven payer."]
        allocation_index: usize,
    },
    #[doc = r" A channel side's scope ownership is unresolved."]
    UnknownParty {
        #[doc = r" Channel whose side could not be scoped."]
        channel_id: ChannelId,
        #[doc = r" Stable side with unresolved ownership."]
        side: PartySide,
    },
    #[doc = r" Both stable protocol sides were not supplied exactly once."]
    InvalidParties {
        #[doc = r" Channel with missing or duplicate sides."]
        channel_id: ChannelId,
    },
    #[doc = r" A required funding input is missing or classified to another channel."]
    FundingInputMismatch {
        #[doc = r" Channel requiring the funding input."]
        channel_id: ChannelId,
        #[doc = r" Expected funding outpoint."]
        expected: OutPoint,
    },
    #[doc = r" A required funding output is missing or classified to another channel."]
    FundingOutputMismatch {
        #[doc = r" Channel requiring the funding output."]
        channel_id: ChannelId,
        #[doc = r" Expected funding outpoint."]
        expected: OutPoint,
    },
    #[doc = r" A proven funding output amount differs from the channel capacity."]
    FundingAmountMismatch {
        #[doc = r" Channel whose declared capacity disagrees with the transaction."]
        channel_id: ChannelId,
        #[doc = r" Declared capacity."]
        expected_sats: u64,
        #[doc = r" Proven funding output value."]
        actual_sats: u64,
    },
    #[doc = r" Contributions, balances, flows, or allocations do not conserve value."]
    ValueMismatch {
        #[doc = r" Channel whose values do not conserve."]
        channel_id: ChannelId,
        #[doc = r" Calculation being validated."]
        context: String,
        #[doc = r" Required total."]
        expected_msats: u64,
        #[doc = r" Supplied or derived total."]
        actual_msats: u64,
    },
    #[doc = r" Actual wallet input/output value disagrees with explicit principal and"]
    #[doc = r" fee allocations. Signed values are positive for net wallet spend."]
    WalletNetMismatch {
        #[doc = r" On-chain wallet whose exact net movement disagrees."]
        #[serde(
            serialize_with = "crate::id_serde::text",
            deserialize_with = "crate::id_serde::connection_id"
        )]
        wallet: ConnectionId,
        #[doc = r" Net spend implied by explicit lifecycle allocations."]
        expected_sats: i128,
        #[doc = r" Net spend proven by transaction inputs and outputs."]
        actual_sats: i128,
    },
    #[doc = r" A referenced close output is absent or has the wrong channel/owner role."]
    CloseOutputMismatch {
        #[doc = r" Channel being closed."]
        channel_id: ChannelId,
        #[doc = r" Side allocating the output."]
        side: PartySide,
        #[doc = r" Referenced transaction output index."]
        vout: u32,
    },
    #[doc = r" An output was allocated more than once or a locally owned close output"]
    #[doc = r" had no allocation."]
    CloseOutputAllocationMismatch {
        #[doc = r" Duplicate or omitted output index."]
        vout: u32,
    },
    #[doc = r" Contributions to a shared claim output do not reproduce its actual"]
    #[doc = r" whole-satoshi value."]
    SharedClaimAllocationMismatch {
        #[doc = r" Channel being closed."]
        channel_id: ChannelId,
        #[doc = r" Shared claim output index."]
        vout: u32,
        #[doc = r" Value proven by the actual transaction output."]
        expected_msats: u64,
        #[doc = r" Sum of explicit per-side contributions."]
        actual_msats: u64,
    },
    #[doc = r" The protocol fee was assigned to a side other than the BOLT payer."]
    ProtocolFeePayerMismatch {
        #[doc = r" Channel whose protocol payer rule was violated."]
        channel_id: ChannelId,
        #[doc = r" Side required to pay under the selected close protocol."]
        expected: PartySide,
        #[doc = r" In-scope Lightning wallet actually charged."]
        #[serde(
            serialize_with = "crate::id_serde::text",
            deserialize_with = "crate::id_serde::connection_id"
        )]
        actual_owner: ConnectionId,
    },
    #[doc = r" A role is invalid for the requested lifecycle planner."]
    UnexpectedRole {
        #[doc = r" Human-readable input or output reference and role."]
        location: String,
    },
}
#[doc = r" Failure to calculate exact amounts or stable lifecycle identifiers."]
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum ChannelPlanError {
    #[doc = r" Input facts overflowed or violated a structural monetary invariant."]
    #[error(transparent)]
    Facts(#[from] LifecycleFactsError),
    #[doc = r" Exact msat arithmetic overflowed."]
    #[error("amount overflow while calculating {calculation}")]
    AmountOverflow {
        #[doc = r" Monetary calculation that exceeded the supported range."]
        calculation: &'static str,
    },
    #[doc = r" A signed amount could not be converted to an unsigned quantity."]
    #[error("amount conversion failed while calculating {calculation}: {source}")]
    AmountConversion {
        #[doc = r" Monetary calculation whose conversion failed."]
        calculation: &'static str,
        #[doc = r" Failed integer conversion."]
        #[source]
        source: std::num::TryFromIntError,
    },
    #[doc = r" A deterministic journal identifier is invalid."]
    #[error("could not construct channel journal id `{value}`: {source}")]
    JournalId {
        #[doc = r" Deterministic identifier text that failed validation."]
        value: String,
        #[source]
        #[doc = r" Identifier validation failure."]
        source: IdError,
    },
    #[doc = r" A deterministic posting line identifier is invalid."]
    #[error("could not construct channel line id `{value}`: {source}")]
    LineId {
        #[doc = r" Deterministic line identifier text that failed validation."]
        value: String,
        #[source]
        #[doc = r" Identifier validation failure."]
        source: IdError,
    },
}
