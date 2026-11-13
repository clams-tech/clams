#![doc = "Review reasons for node-wallet wallet receipts."]
use super::NodeWalletTransactionPurpose;

#[doc = r" Evidence or classification gap that prevents an automatic wallet receipt."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeWalletReceiptReviewReason {
    #[doc = r" The source row or caller classification is outside this narrow path."]
    Source(NodeWalletReceiptSourceReason),
    #[doc = r" The consensus transaction shape is outside this narrow path."]
    Shape(NodeWalletReceiptShapeReason),
    #[doc = r" Input or output ownership evidence is missing or disqualifying."]
    Ownership(NodeWalletReceiptOwnershipReason),
    #[doc = r" The owned outputs carry no positive amount or overflow when summed."]
    Amount(NodeWalletReceiptAmountReason),
    #[doc = r" Inclusion or timestamp metadata is absent or incoherent."]
    Metadata(NodeWalletReceiptMetadataReason),
    #[doc = r" Journal planning unexpectedly skipped or reviewed validated receipt facts."]
    PlannerOutcome,
}

#[doc = r" Source or classification gap that prevents an automatic wallet receipt."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeWalletReceiptSourceReason {
    #[doc = r" The decoded row did not come from LND transaction history."]
    WrongNativeProtocol,
    #[doc = r" The source record is not mapped to the asserted node wallet."]
    SourceWalletMismatch,
    #[doc = r" The caller identified a funding, close, or sweep transaction."]
    SpecializedPurpose(NodeWalletTransactionPurpose),
}

#[doc = r" Transaction shape that prevents an automatic wallet receipt."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeWalletReceiptShapeReason {
    #[doc = r" Coinbase receipts use the dedicated mining path."]
    Coinbase,
    #[doc = r" A consensus transaction lacks inputs or outputs."]
    EmptyTransactionShape,
    #[doc = r" Input, output, or audit cardinality exceeds the configured bound."]
    ItemLimitExceeded,
}

#[doc = r" Ownership evidence gap that prevents an automatic wallet receipt."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeWalletReceiptOwnershipReason {
    #[doc = r" A native previous-outpoint row is missing or out of order."]
    PreviousOutpointRowsIncomplete,
    #[doc = r" An input's previous output is explicitly owned by this node wallet."]
    NodeOwnedInput {
        #[doc = r" Position of the input explicitly marked as owned by the node wallet."]
        input_index: u32,
    },
    #[doc = r" An input's ownership field is absent."]
    UnknownInputOwnership {
        #[doc = r" Position of the input whose ownership is unknown."]
        input_index: u32,
    },
    #[doc = r" A native output ownership row is missing or out of order."]
    OutputOwnershipRowsIncomplete,
    #[doc = r" An output's ownership field is absent."]
    UnknownOutputOwnership {
        #[doc = r" Consensus output index whose ownership is unknown."]
        vout: u32,
    },
}

#[doc = r" Amount gap that prevents an automatic wallet receipt."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeWalletReceiptAmountReason {
    #[doc = r" No positive output is explicitly owned by this node wallet."]
    NoPositiveOwnedOutput,
    #[doc = r" Exact owned output values exceed the satoshi integer range when summed."]
    OwnedOutputAmountOverflow,
}

#[doc = r" Metadata gap that prevents an automatic wallet receipt."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeWalletReceiptMetadataReason {
    #[doc = r" LND block hash, height, or positive confirmation count is absent/incoherent."]
    InvalidInclusionMetadata,
    #[doc = r" LND transaction timestamp is absent or outside `DateTime`'s range."]
    InvalidTransactionTimestamp,
}
