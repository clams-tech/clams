#![doc = r" Bitcoin wallet receipts of an LND node's own on-chain wallet, from native LND history."]
#![doc = r""]
#![doc = r" The caller supplies a retained LND transaction row, its source evidence,"]
#![doc = r" source-to-wallet binding, the single node wallet scope, network, asset, and a"]
#![doc = r" purpose classification. The caller must invoke this path only under the"]
#![doc = r" persisted node-wallet receipt opt-in and after excluding channel funding,"]
#![doc = r" close, sweep, and other specialized reservations. The source wallet must be"]
#![doc = r" the asserted node wallet."]
#![doc = r""]
#![doc = r" A receipt is planned only when the native row is LND transaction history,"]
#![doc = r" every consensus input has an exact ordered native previous-outpoint row"]
#![doc = r" asserted outside this node wallet, every consensus output has an ordered"]
#![doc = r" ownership assertion, and LND's positive amount exactly equals the sum of"]
#![doc = r" positive consensus outputs explicitly owned by the node. Positive"]
#![doc = r" confirmations, height, block hash, and a usable LND transaction timestamp"]
#![doc = r" are also required. Any incomplete or inconsistent fact returns a structured"]
#![doc = r" review outcome rather than a journal."]
#![doc = r""]
#![doc = r" The journal debits the node wallet asset and credits unresolved counterparty"]
#![doc = r" clearing for the exact owned output value. LND transaction time is retained as"]
#![doc = r" effective time; it is not represented as the block timestamp. This path"]
#![doc = r" does not assign an external sender fee, infer income or another economic purpose, or"]
#![doc = r" create generic Bitcoin confirmation evidence. Callers remain responsible for"]
#![doc = r" durable opt-in policy, specialized-purpose reservations, account rules, and"]
#![doc = r" snapshot completeness."]

mod prepare;
mod request;
mod review;
mod review_reason;
mod types;

pub use prepare::prepare_node_wallet_receipt;
pub use request::{NodeWalletReceiptRequest, NodeWalletTransactionPurpose};
pub use review::{NodeWalletReceiptOutcome, NodeWalletReceiptReview};
pub use review_reason::{
    NodeWalletReceiptAmountReason, NodeWalletReceiptMetadataReason,
    NodeWalletReceiptOwnershipReason, NodeWalletReceiptReviewReason, NodeWalletReceiptShapeReason,
    NodeWalletReceiptSourceReason,
};
pub use types::{
    MAX_NODE_WALLET_WALLET_RECEIPT_ITEMS, NodeWalletReceipt, NodeWalletReceiptAudit,
    NodeWalletReceiptInclusion, NodeWalletReceiptOwnedOutput,
};

