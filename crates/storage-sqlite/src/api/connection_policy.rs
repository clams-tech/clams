#![doc = "One typed accounting policy record per connection, with one revision."]

use crate::api::StorageError;
use clams_bitcoin::policy::BitcoinWalletPolicy;
use clams_ledger::Revision;
pub use clams_source::liquid_policy::LiquidPolicy;
use clams_source::nwc_receipt_policy::NwcReceiptPolicyEntry;
use serde::{Deserialize, Serialize};

const CONNECTION_POLICY_VERSION: u32 = 1;

#[derive(Deserialize, Serialize)]
struct PersistedConnectionPolicy {
    version: u32,
    policy: ConnectionPolicy,
}

#[doc = "Everything the user decided about how one connection is accounted for."]
#[doc = ""]
#[doc = "Each section applies to one connection kind: `nwc_receipts` to NWC, `bitcoin` to"]
#[doc = "Address, xpub and descriptor wallets, `liquid` to Liquid descriptors. The record is"]
#[doc = "stored whole under one revision; changing any part replaces the record."]
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct ConnectionPolicy {
    #[doc = "Explicit fee attribution and beneficial operating-capital choice for this connection."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lightning_profitability:
        Option<clams_journal::lightning_policy::LightningProfitabilityPolicy>,
    #[doc = "Exact authority for incoming NWC receipts, keyed by the wallet service's transaction id."]
    #[serde(default)]
    pub nwc_receipts: Vec<NwcReceiptPolicyEntry>,
    #[doc = "Ownership, purposes, funding and closing for an on-chain wallet connection."]
    #[serde(default)]
    pub bitcoin: Option<BitcoinWalletPolicy>,
    #[doc = "Optional native-to-ledger asset choices for a Liquid connection."]
    #[serde(default)]
    pub liquid: Option<LiquidPolicy>,
    #[doc = "Chart accounts for value whose counterparty or purpose is unknown."]
    #[serde(default)]
    pub unknown_counterparties: Option<UnknownCounterpartyAccounts>,
}

#[doc = "Chart accounts, by account UUID, that book receipts and sends whose purpose Clams cannot know."]
#[doc = ""]
#[doc = "A side left out keeps the standard account: uncategorized income for receipts, uncategorized"]
#[doc = "expense for sends. Receipts must be an income account and sends an expense account."]
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct UnknownCounterpartyAccounts {
    #[doc = "Income account for receipts from an unknown counterparty, including channel pushes from a peer."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipts: Option<String>,
    #[doc = "Expense account for sends to an unknown counterparty, including channel pushes to a peer."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sends: Option<String>,
}

#[doc = "A connection's policy and the revision it was stored at."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StoredConnectionPolicy {
    #[doc = "Positive revision, advanced by one on every change."]
    pub revision: Revision,
    #[doc = "The stored policy."]
    pub policy: ConnectionPolicy,
}

impl ConnectionPolicy {
    #[doc = "Encodes the record as the versioned JSON bytes stored in `connection_policies.record`."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails when the record cannot be serialized."]
    pub fn encode(&self) -> Result<Vec<u8>, StorageError> {
        let wrapped = PersistedConnectionPolicy {
            version: CONNECTION_POLICY_VERSION,
            policy: self.clone(),
        };
        serde_json::to_vec(&wrapped)
            .map_err(|error| StorageError::backend("encoding connection policy", error))
    }

    #[doc = "Decodes bytes written by [`ConnectionPolicy::encode`]."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Reports unsupported format or corruption when the bytes are not a valid policy record."]
    pub fn decode(bytes: &[u8]) -> Result<Self, StorageError> {
        let wrapped: PersistedConnectionPolicy =
            crate::tolerant_json::from_slice(bytes).map_err(StorageError::corrupt_because(
                "stored connection policy is not a valid policy record; set the policy again",
            ))?;
        if wrapped.version != CONNECTION_POLICY_VERSION {
            return Err(StorageError::UnsupportedFormat {
                component: "connection policy",
                version: wrapped.version,
            });
        }
        Ok(wrapped.policy)
    }
}
