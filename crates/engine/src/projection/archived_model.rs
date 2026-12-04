#![doc = "`OfflineDecodeError`: offline archive decoding failures."]

use super::{
    AccountRules, AssetId, ConnectionId, DatasetKind, Error, JournalEnvelope, NormalizeError,
};
use serde::{Deserialize, Serialize};

#[doc = r" Offline archive decoding failure."]
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum OfflineDecodeError {
    #[doc = r" The requested archive network contradicts the retained source context."]
    #[error("archive network does not match the archived observation context")]
    NetworkMismatch,
    #[doc = r" The selected current decoder rejected the archived original bytes."]
    #[error(transparent)]
    Decode(#[from] NormalizeError),
}

#[doc = r" Explicit policy/configuration needed to journalize archived Lightning facts."]
#[derive(Debug, Clone)]
pub(crate) struct ArchivedLightningOptions {
    #[doc = r" Bitcoin network used by the journal facts."]
    pub network: clams_journal::lightning::Network,
    #[doc = r" Asset identity representing Bitcoin millisatoshi precision."]
    pub asset: AssetId,
    #[doc = r" Fully validated default and user account rules."]
    pub rules: AccountRules,
    #[doc = r" Source decoder version applied to retained original bytes."]
    pub decoder_version: u32,
    #[doc = r" The node's native channel identifiers and the funding outpoints they name; empty for"]
    #[doc = r" wallets without channels."]
    pub channels: clams_journal::instruments::ChannelDirectory,
}

#[doc = r" Closed authority profiles for connection-scoped current-state archive."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScopedArchiveProfile {
    #[doc = r" Core Lightning invoices, payments and forwards from their updated histories."]
    CoreLnUpdatedHistory,
    #[doc = r" LND invoices, outgoing payments and forwards from their native streams."]
    LndCurrentState,
    #[doc = r" LND invoices, outgoing payments and forwards retained as exact gRPC"]
    #[doc = r" protobuf rows under the distinct gRPC source identity."]
    LndGrpcCurrentState,
    #[doc = "Mapped Lightning CSV settlements and partial channel evidence."]
    LightningCsv,
}

impl ScopedArchiveProfile {
    pub(crate) const fn datasets(self) -> &'static [DatasetKind] {
        match self {
            Self::CoreLnUpdatedHistory => {
                &clams_source::settlement_datasets::CORE_LN_SETTLEMENT_DATASETS
            }
            Self::LightningCsv => &[
                DatasetKind::Invoices,
                DatasetKind::Payments,
                DatasetKind::Forwards,
                DatasetKind::Channels,
                DatasetKind::ChannelMovements,
                DatasetKind::ChainMovements,
            ],
            Self::LndCurrentState | Self::LndGrpcCurrentState => {
                &clams_source::settlement_datasets::LND_SETTLEMENT_DATASETS
            }
        }
    }
}

impl ArchivedLightningOptions {
    #[doc = r" Builds the version-one standard chart Lightning policy for explicit wallets."]
    #[doc = r""]
    #[doc = r" The chart account identities are stable library constants. Callers still"]
    #[doc = r" choose the Bitcoin asset identity, network, wallet scope, and optional"]
    #[doc = r" user rule overrides explicitly."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns a standard chart/rule composition error."]
    pub(crate) fn standard_v1(
        network: clams_journal::lightning::Network,
        asset: AssetId,
        wallets: &[ConnectionId],
        (chart, user): (
            &clams_chart::ChartOfAccounts,
            clams_journal::rules::RuleConfig,
        ),
        decoder_version: u32,
    ) -> Result<Self, clams_core::StandardRulesError> {
        let rules = clams_core::build_standard_lightning_rules(chart, wallets, user)?;
        Ok(Self {
            network,
            asset,
            rules,
            decoder_version,
            channels: clams_journal::instruments::ChannelDirectory::default(),
        })
    }
}

#[doc = r" Whether an archived record was skipped or prevents complete projection."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchivedJournalIssueKind {
    #[doc = r" The pure journal library proved that no journal is required."]
    Skipped,
    #[doc = r" Evidence is pending, unresolved, or unsupported and needs review."]
    NeedsReview,
    #[doc = r" Pure fact construction or journalization failed."]
    Failed,
}

#[doc = r" Safe durable outcome for one archived source record that did not post."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchivedJournalIssue {
    #[doc = "Known source event origin carried to the typed issue column, omitted from the encoded reason."]
    #[serde(skip)]
    pub event_id: Option<String>,
    #[doc = r" Stable source observation identity."]
    pub observation_id: String,
    #[doc = r" Outcome class used to derive build/report coverage."]
    pub kind: ArchivedJournalIssueKind,
    #[doc = r" Safe explanation containing no original payload bytes."]
    pub detail: String,
    #[doc = r" Exact single-source authority that may replace this issue on a scoped archive."]
    pub source_authority: Option<String>,
}

#[doc = r" Exact archived source scope which can replace one retained issue."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchivedSourceIssueAuthority {
    #[doc = r" Canonical contributing connection identity."]
    pub connection_id: String,
    #[doc = r" Canonical contributing dataset JSON."]
    pub dataset: String,
    #[doc = r" Canonical immutable native-source scope JSON."]
    pub source_scope: String,
    #[doc = r" Canonical normalization dependency-version JSON."]
    pub normalization_version: String,
}

#[doc = r" Independently journalized result for one archived Lightning source record."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ArchivedLightningProjection {
    #[doc = r" Validated journal groups produced by the pure library."]
    pub journals: Vec<JournalEnvelope>,
    #[doc = r" Explicit skipped/review/failure outcomes."]
    pub issues: Vec<ArchivedJournalIssue>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ArchivedSourceBinding {
    pub(crate) profile: ScopedArchiveProfile,
    pub(crate) connection_id: clams_ledger::ConnectionId,
    pub(crate) connection_generation: u64,
    pub(crate) configuration_revision: u64,
    pub(crate) configuration_reference: String,
    pub(crate) data_revision: u64,
    pub(crate) bitcoin_asset: String,
    pub(crate) source_scope: clams_storage_sqlite::api::IngestSourceScope,
    pub(crate) normalization_version: clams_source::NormalizationVersion,
}
