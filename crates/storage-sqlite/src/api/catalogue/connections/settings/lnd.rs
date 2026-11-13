#![doc = r" LND connection settings and sync profile."]

use super::{
    ConfigurationReason, Deserialize, LightningNodeSourceNamespace, MAX_CONNECTION_ENDPOINT_BYTES,
    Serialize, StorageError, bounded_text, fmt, within,
};
use clams_ledger::OnchainSourceId;

#[doc = r" Closed sync surface selected for one current-format LND connection."]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(from = "LndSyncProfileWire", rename_all = "snake_case", tag = "kind")]
pub enum LndSyncProfile {
    #[doc = r" Invoice, payment, and forwarding settlement history only."]
    SettlementHistory,
    #[doc = r" Settlement history plus wallet transactions and channel snapshots."]
    SettlementAndNative {
        #[doc = r" Inclusive first block height requested from LND."]
        transaction_start_height: u32,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case", tag = "kind")]
enum LndSyncProfileWire {
    SettlementHistory {},
    SettlementAndNative { transaction_start_height: u32 },
}

impl From<LndSyncProfileWire> for LndSyncProfile {
    fn from(wire: LndSyncProfileWire) -> Self {
        match wire {
            LndSyncProfileWire::SettlementHistory {} => Self::SettlementHistory,
            LndSyncProfileWire::SettlementAndNative {
                transaction_start_height,
            } => Self::SettlementAndNative {
                transaction_start_height,
            },
        }
    }
}

impl LndSyncProfile {
    #[doc = r" Whether this profile includes transaction and channel sync."]
    #[must_use]
    pub const fn includes_native(self) -> bool {
        matches!(self, Self::SettlementAndNative { .. })
    }

    #[doc = r" First requested transaction height when native sync is enabled."]
    #[must_use]
    pub const fn transaction_start_height(self) -> Option<u32> {
        match self {
            Self::SettlementHistory => None,
            Self::SettlementAndNative {
                transaction_start_height,
            } => Some(transaction_start_height),
        }
    }
}

#[doc = r" Closed wire transport selected for one current-format LND connection."]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LndTransport {
    #[doc = r" Bounded LND REST JSON sync."]
    Rest,
    #[doc = r" Bounded LND gRPC protobuf sync."]
    Grpc,
    #[doc = r" Bounded LNC mailbox transport carrying the same gRPC protobuf source."]
    Lnc,
}

impl LndTransport {
    #[doc = r" Returns the exact current source identity for this transport."]
    #[must_use]
    pub fn source_version(&self) -> clams_source::SourceVersion {
        match self {
            Self::Rest => clams_source::lnd_rest::source_version(),
            Self::Grpc | Self::Lnc => clams_source::lnd_grpc::source_version(),
        }
    }

    #[doc = r" Returns the exact current normalization identity for this transport."]
    #[doc = r""]
    #[doc = r" REST and gRPC identities are separate namespaces; LNC shares gRPC identity."]
    #[must_use]
    pub const fn normalization_version(&self) -> clams_source::NormalizationVersion {
        match self {
            Self::Rest => clams_source::lnd_rest::normalization_version(),
            Self::Grpc | Self::Lnc => clams_source::lnd_grpc::normalization_version(),
        }
    }

    #[doc = r" Returns the exact prefix binding later-fetch revision authority."]
    #[doc = r""]
    #[doc = r" REST runs keep the historical `lnd-rest-current-state-v1` domain bytes;"]
    #[doc = r" gRPC and LNC runs share a domain separate from REST cursor progress."]
    #[must_use]
    pub const fn revision_domain_prefix(self) -> &'static str {
        match self {
            Self::Rest => "lnd-rest-current-state-v1",
            Self::Grpc | Self::Lnc => "lnd-grpc-current-state-v1",
        }
    }
}

#[doc = r" Credential-free settings for bounded LND sync over the selected transport."]
#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LndConnectionConfiguration {
    #[doc = r" Required current-format sync profile."]
    pub profile: LndSyncProfile,
    #[doc = r" Required wire transport; selects the exact source version for stream identity."]
    pub transport: LndTransport,
    #[doc = r" Optional explicitly selected Bitcoin source for native history replay."]
    #[serde(
        default,
        serialize_with = "super::super::super::serialization::onchain_source_id::serialize_optional",
        deserialize_with = "super::super::super::serialization::onchain_source_id::deserialize_optional"
    )]
    pub onchain_source_id: Option<OnchainSourceId>,
    #[doc = r" User-selected LND base endpoint; transport performs semantic parsing."]
    pub endpoint: String,
    #[doc = r" Expected node identity, checked against retained `GetInfo` evidence."]
    pub node_id: bitcoin::secp256k1::PublicKey,
    #[doc = r" Expected Bitcoin network, checked against retained `GetInfo` evidence."]
    pub network: bitcoin::Network,
}

impl LndConnectionConfiguration {
    #[doc = r" Validates storage-level endpoint text and the profile start height."]
    #[doc = r""]
    #[doc = r" The transport crate remains the authority for endpoint URL semantics."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid input for malformed endpoint text or a start height"]
    #[doc = r" outside the block height range."]
    pub fn validate(&self) -> Result<(), StorageError> {
        Ok(self.check()?)
    }

    #[doc = r" Checks endpoint text and the profile start height."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the first broken field."]
    pub fn check(&self) -> Result<(), ConfigurationReason> {
        bounded_text("endpoint", &self.endpoint, MAX_CONNECTION_ENDPOINT_BYTES)?;
        match self.profile {
            LndSyncProfile::SettlementHistory => Ok(()),
            LndSyncProfile::SettlementAndNative {
                transaction_start_height,
            } => within(
                "profile.transaction_start_height",
                u64::from(transaction_start_height),
                0,
                i32::MAX.unsigned_abs().into(),
            ),
        }
    }

    #[doc = r" Builds the exact live-profile stream identity shared by native streams."]
    #[doc = r""]
    #[doc = r" This derives the exact source version selected by the transport, the"]
    #[doc = r" exact network and canonical node participant; it does not establish"]
    #[doc = r" ownership or validate remote node claims."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects invalid settings or an invalid source identity."]
    pub fn source_scope(&self) -> Result<crate::api::IngestSourceScope, StorageError> {
        self.validate()?;
        super::lightning_node::node_source_scope(
            "LND",
            &self.transport.source_version(),
            self.network,
            &self.node_id,
        )
    }

    #[doc = r" Builds the stable native node namespace used for durable reservation."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects invalid settings or source authority."]
    pub fn source_namespace(&self) -> Result<LightningNodeSourceNamespace, StorageError> {
        LightningNodeSourceNamespace::try_from_scope(&self.source_scope()?)
    }
}

impl fmt::Debug for LndConnectionConfiguration {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("LndConnectionConfiguration(<redacted>)")
    }
}

