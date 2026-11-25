#![doc = "Managed transfer endpoint input, direction and fee types with their validation."]
use crate::fingerprint_encoding::fingerprint_len_bytes;
use bitcoin::hashes::{Hash, HashEngine, sha256};
use clams_ledger::{Amount, AssetId, ConnectionId, DateTime, JournalId, LineId, Utc};
use serde::{Deserialize, Serialize};

use super::ManagedTransferError;
use crate::JournalPlan;
use crate::decisions::TransferLinkKey;
use crate::managed::{ManagedEvent, ManagedKind, plan_managed_event};
use crate::movement::{Charge, ChargeKind, Custody, Holding, Quantity};

#[doc = r" Maximum bytes in a retained transfer identifier."]
pub const MAX_TRANSFER_ID_BYTES: usize = 512;
#[doc = r" Explicit direction of one managed BTC principal."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransferDirection {
    #[doc = r" Principal leaves the managed account, excluding fees."]
    Withdrawal,
    #[doc = r" Gross principal enters the managed account, before fees."]
    Deposit,
}
#[doc = r" One separately source-identified BTC fee, never an inferred difference."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransferFee {
    #[doc = r" Stable source fee identifier."]
    pub id: String,
    #[doc = r" Positive exact fee in millisatoshis."]
    pub amount_msat: u64,
}
#[doc = r" Transport facts for one explicitly normalized managed BTC event."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManagedTransferEndpointInput {
    #[doc = r" Wallet-scoped event identity, including provider stream namespace."]
    pub source_id: String,
    #[doc = r" Logical managed wallet UUID."]
    pub wallet_id: String,
    #[doc = r" Caller-defined BTC asset UUID, verified by application composition."]
    pub asset_id: String,
    #[doc = r" Monotonically increasing caller-owned source revision, starting at one."]
    pub revision: u64,
    #[doc = r" Bitcoin network name."]
    pub network: String,
    #[doc = r" Source settlement timestamp in RFC3339 form."]
    pub settled_at: String,
    #[doc = r" Explicit source principal direction."]
    pub direction: TransferDirection,
    #[doc = r" Positive gross principal in exact millisatoshis."]
    pub principal_msat: u64,
    #[doc = r" Complete separately identified BTC fee collection."]
    pub fees: Vec<TransferFee>,
    #[doc = r" Optional canonical lowercase 64-hex Bitcoin transaction ID linking this transfer to chain evidence."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub txid: Option<String>,
    #[doc = r" Optional canonical lowercase 64-hex Lightning payment hash linking this transfer to an owned Lightning settlement; never set together with `txid`."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payment_hash: Option<String>,
}
#[doc = r" Validated, canonical, serializable source snapshot; deserialization validates it."]
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "ManagedTransferEndpointInput")]
pub struct ManagedTransferEndpoint {
    facts: Box<ManagedTransferEndpointInput>,
}
impl Serialize for ManagedTransferEndpoint {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.facts.serialize(serializer)
    }
}
impl From<ManagedTransferEndpoint> for ManagedTransferEndpointInput {
    fn from(value: ManagedTransferEndpoint) -> Self {
        *value.facts
    }
}
impl TryFrom<ManagedTransferEndpointInput> for ManagedTransferEndpoint {
    type Error = ManagedTransferError;
    fn try_from(mut facts: ManagedTransferEndpointInput) -> Result<Self, Self::Error> {
        bounded_id(&facts.source_id)?;
        JournalId::new(&facts.source_id)?;
        if facts.wallet_id.len() != 36
            || facts.asset_id.len() != 36
            || facts.network.len() > 16
            || facts.revision == 0
            || facts.principal_msat == 0
            || facts.fees.len() > crate::movement::MAX_CHARGES
        {
            return Err(ManagedTransferError::InvalidEndpoint);
        }
        facts.wallet_id = facts.wallet_id.parse::<ConnectionId>()?.to_string();
        facts.asset_id = facts.asset_id.parse::<AssetId>()?.to_string();
        facts.network = facts
            .network
            .parse::<bitcoin::Network>()
            .map_err(|error| ManagedTransferError::unparsable("network", &error))?
            .to_string();
        facts.settled_at = timestamp(&facts.settled_at)?.to_rfc3339();
        if facts.txid.is_some() && facts.payment_hash.is_some() {
            return Err(ManagedTransferError::InvalidEndpoint);
        }
        if let Some(hash) = &mut facts.payment_hash {
            *hash = hash
                .parse::<sha256::Hash>()
                .map_err(|error| ManagedTransferError::unparsable("payment hash", &error))?
                .to_string();
        }
        if let Some(txid) = &mut facts.txid {
            *txid = txid
                .parse::<bitcoin::Txid>()
                .map_err(|error| ManagedTransferError::unparsable("txid", &error))?
                .to_string();
        }
        for fee in &facts.fees {
            bounded_id(&fee.id)?;
        }
        facts.fees.sort_by(|left, right| left.id.cmp(&right.id));
        let value = Self {
            facts: Box::new(facts),
        };
        value.event()?;
        Ok(value)
    }
}
impl ManagedTransferEndpoint {
    #[doc = r" Returns immutable canonical source facts."]
    #[must_use]
    pub const fn facts(&self) -> &ManagedTransferEndpointInput {
        &self.facts
    }
    #[doc = r" Returns the canonical lowercase Bitcoin transaction ID when reported by the source."]
    #[must_use]
    pub fn txid(&self) -> Option<&str> {
        self.facts.txid.as_deref()
    }
    #[doc = r" Returns the canonical lowercase Lightning payment hash when reported by the source."]
    #[must_use]
    pub fn payment_hash(&self) -> Option<&str> {
        self.facts.payment_hash.as_deref()
    }
    #[doc = r" Returns the `journals.link_key` naming the on-chain transaction or Lightning payment that settled"]
    #[doc = r" this transfer, when the source reported one."]
    #[must_use]
    pub fn link_key(&self) -> Option<Vec<u8>> {
        let network = self.facts.network.as_str();
        match (self.txid(), self.payment_hash()) {
            (Some(txid), _) => Some(TransferLinkKey::Txid { network, txid }.to_bytes()),
            (None, Some(hash)) => Some(TransferLinkKey::PaymentHash { network, hash }.to_bytes()),
            (None, None) => None,
        }
    }
    #[doc = r" Returns the validated wallet identity."]
    #[doc = r" # Errors"]
    #[doc = r" Returns an identifier error if stored facts are invalid."]
    pub fn wallet(&self) -> Result<ConnectionId, ManagedTransferError> {
        Ok(self.facts.wallet_id.parse()?)
    }
    #[doc = r" Returns the validated asset identity."]
    #[doc = r" # Errors"]
    #[doc = r" Returns an identifier error if stored facts are invalid."]
    pub fn asset(&self) -> Result<AssetId, ManagedTransferError> {
        Ok(self.facts.asset_id.parse()?)
    }
    #[doc = r" Plans the original independent source journal, preserving every fee and timestamp."]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error if the managed event cannot be planned."]
    pub fn plan(&self) -> Result<JournalPlan, ManagedTransferError> {
        Ok(plan_managed_event(&self.event()?)?)
    }
    #[doc = r" Commits to every canonical source fact, including revision and fee identities."]
    #[must_use]
    pub fn fingerprint(&self) -> [u8; 32] {
        let mut engine = sha256::Hash::engine();
        for field in [
            "clams:managed-transfer-endpoint:v1",
            &self.facts.source_id,
            &self.facts.wallet_id,
            &self.facts.asset_id,
            &self.facts.network,
            &self.facts.settled_at,
        ] {
            engine.input(&fingerprint_len_bytes(field.len()));
            engine.input(field.as_bytes());
        }
        engine.input(&self.facts.revision.to_be_bytes());
        engine.input(&[match self.facts.direction {
            TransferDirection::Withdrawal => 0,
            TransferDirection::Deposit => 1,
        }]);
        engine.input(&self.facts.principal_msat.to_be_bytes());
        engine.input(&fingerprint_len_bytes(self.facts.fees.len()));
        for fee in &self.facts.fees {
            engine.input(&fingerprint_len_bytes(fee.id.len()));
            engine.input(fee.id.as_bytes());
            engine.input(&fee.amount_msat.to_be_bytes());
        }
        for (tag, value) in [
            (&b"txid"[..], &self.facts.txid),
            (&b"payment-hash"[..], &self.facts.payment_hash),
        ] {
            if let Some(value) = value {
                engine.input(tag);
                engine.input(&fingerprint_len_bytes(value.len()));
                engine.input(value.as_bytes());
            }
        }
        sha256::Hash::from_engine(engine).to_byte_array()
    }
    #[doc = r" Returns the independent managed source event with gross principal and all fees."]
    #[doc = r""]
    #[doc = r" Preserves source identity, wallet, asset, settlement time and canonical fee"]
    #[doc = r" identities. Direction does not establish a linked transfer or economic"]
    #[doc = r" classification. Retain this endpoint separately for network, source revision"]
    #[doc = r" and fingerprint evidence, which are not fields of [`ManagedEvent`]."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error if the stored identifiers, timestamp or managed facts are invalid."]
    pub fn event(&self) -> Result<ManagedEvent, ManagedTransferError> {
        let wallet = self.wallet()?;
        let asset = self.asset()?;
        let charges = self
            .facts
            .fees
            .iter()
            .map(|fee| {
                Ok(Charge {
                    id: LineId::new(&fee.id)?,
                    holding: Holding {
                        wallet,
                        custody: Custody::Managed,
                        quantity: Quantity {
                            asset,
                            amount: Amount::from_msats(fee.amount_msat),
                        },
                    },
                    kind: ChargeKind::Fee,
                })
            })
            .collect::<Result<Vec<_>, ManagedTransferError>>()?;
        Ok(ManagedEvent::try_new(
            JournalId::new(&self.facts.source_id)?,
            wallet,
            timestamp(&self.facts.settled_at)?,
            match self.facts.direction {
                TransferDirection::Withdrawal => ManagedKind::Withdrawal,
                TransferDirection::Deposit => ManagedKind::Deposit,
            },
            Quantity {
                asset,
                amount: Amount::from_msats(self.facts.principal_msat),
            },
            charges,
        )?)
    }
}
pub(super) fn bounded_id(value: &str) -> Result<(), ManagedTransferError> {
    if value.len() > MAX_TRANSFER_ID_BYTES {
        return Err(ManagedTransferError::InvalidEndpoint);
    }
    JournalId::new(value)?;
    Ok(())
}
pub(super) fn timestamp(value: &str) -> Result<DateTime<Utc>, ManagedTransferError> {
    if value.len() > 64 {
        return Err(ManagedTransferError::InvalidEndpoint);
    }
    DateTime::parse_from_rfc3339(value)
        .map(|time| time.with_timezone(&Utc))
        .map_err(|error| ManagedTransferError::unparsable("timestamp", &error))
}
