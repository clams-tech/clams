#![doc = r" Lot accounting errors."]

use clams_ledger::AmountError;
use thiserror::Error;
#[doc = r" A validation or exact arithmetic failure; inventory events fail atomically."]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LotError {
    #[doc = "The selection policy name is not supported."]
    #[error("unknown lot method; choose fifo, lifo, hifo, lofo or average_cost")]
    InvalidSelectionPolicy,
    #[doc = r" Reference must be nonempty, trimmed, bounded and free of control characters."]
    #[error("reference must be nonempty, trimmed, bounded and free of control characters")]
    InvalidReference,
    #[doc = r" Inventory limits must be positive."]
    #[error("inventory limits must be positive")]
    InvalidLimits,
    #[doc = r" Bitcoin and basis assets must differ and precision must be supported."]
    #[error("bitcoin and basis assets must differ and precision must be supported")]
    InvalidScope,
    #[doc = r" Bitcoin quantity must be positive at precision three."]
    #[error("bitcoin quantity must be positive at precision three")]
    InvalidQuantity,
    #[doc = r" Economic recognition cannot follow causal inventory application."]
    #[error("economic recognition time follows causal inventory time")]
    InvalidRecognitionTime,
    #[doc = r" Basis precision does not match pool scope."]
    #[error("basis precision does not match pool scope")]
    InvalidBasisPrecision,
    #[doc = r" Basis amount is invalid for this acquisition (for example, loss basis exceeds gain basis)."]
    #[error("basis amount is invalid for this acquisition")]
    InvalidBasis,
    #[doc = r" Payment allocation changed a selection's known or unknown basis classification."]
    #[error("payment allocation basis classification does not match the selected lot")]
    BasisKindMismatch,
    #[doc = r" Event pool does not match inventory scope."]
    #[error("event pool does not match inventory scope")]
    PoolMismatch,
    #[doc = r" Opening scope or selection policy differs from the requested inventory."]
    #[error("opening scope or selection policy differs from the requested inventory")]
    OpeningContextMismatch,
    #[doc = r" Remaining lot quantity must be positive and no greater than original quantity."]
    #[error("remaining lot quantity must be positive and no greater than original quantity")]
    InvalidRemaining,
    #[doc = r" Transfer positions must differ."]
    #[error("transfer positions must differ")]
    SameCustody,
    #[doc = r" Event key must follow the current cursor."]
    #[error("event key must follow the current cursor")]
    OutOfOrder,
    #[doc = r" Open lot event identity is duplicated."]
    #[error("open lot event identity is duplicated")]
    DuplicateLot,
    #[doc = r" Opening custody is duplicated."]
    #[error("opening custody is duplicated")]
    DuplicateCustody,
    #[doc = r" Opening lot occurs after opening cursor."]
    #[error("opening lot occurs after opening cursor")]
    FutureOpeningLot,
    #[doc = r" Opening lot quantities differ from custody plus transit quantities."]
    #[error("opening lot quantities differ from custody plus transit quantities")]
    OpeningQuantityMismatch,
    #[doc = r" Open lot limit exceeded."]
    #[error("open lot limit exceeded")]
    OpenLotLimit,
    #[doc = r" Custody limit exceeded."]
    #[error("custody limit exceeded")]
    CustodyLimit,
    #[doc = r" Disposal selection limit exceeded."]
    #[error("disposal selection limit exceeded")]
    SelectionLimit,
    #[doc = r" Pool inventory is insufficient."]
    #[error("pool inventory is insufficient")]
    InsufficientInventory,
    #[doc = r" Source custody balance is insufficient."]
    #[error("source custody balance is insufficient")]
    InsufficientCustodyBalance,
    #[doc = r" Inventory has no event cursor."]
    #[error("inventory has no event cursor")]
    MissingCursor,
    #[doc = r" Transfer endpoints must have distinct identities and increasing keys."]
    #[error("transfer endpoints must have distinct identities and increasing keys")]
    InvalidTransferOrder,
    #[doc = r" Active transfer identity is duplicated."]
    #[error("active transfer identity is duplicated")]
    DuplicateTransfer,
    #[doc = r" Pending transfer limit exceeded."]
    #[error("pending transfer limit exceeded")]
    PendingTransferLimit,
    #[doc = r" Arrival has no matching active transfer."]
    #[error("arrival has no matching active transfer")]
    MissingTransfer,
    #[doc = r" Arrival differs from the complete bound departure plan."]
    #[error("arrival differs from the complete bound departure plan")]
    TransferMismatch,
    #[doc = r" Pending transfer does not span the opening cursor."]
    #[error("pending transfer does not span the opening cursor")]
    InvalidOpeningTransfer,
    #[doc = r" Custody outputs, transit principal and fee do not conserve gross inputs."]
    #[error("custody quantities do not conserve gross inputs")]
    CustodyQuantityMismatch,
    #[doc = r" Custody credit count exceeds the bounded event limit."]
    #[error("custody credit limit exceeded")]
    CustodyCreditLimit,
    #[doc = r" Exact amount arithmetic failed."]
    #[error(transparent)]
    Amount(#[from] AmountError),
}
