#![doc = "Journal projection from retained source evidence into the accepted journal generation."]

use std::{
    fs::{self, File, OpenOptions},
    io,
    path::{Path, PathBuf},
};

use clams_journal::artifact::{ArtifactCoverage, ArtifactError};
use clams_journal::{
    JournalEnvelope, LightningJournalizeOutcome, journalize_lightning,
    lightning::{
        AmpSetId, CorrelationGroupId, ForwardId, InvoiceId, LightningGroupKey, LightningSkipReason,
        PaymentAddress, PaymentHash, PaymentId, SettledForward, SettledInvoice, SettledPayment,
        SettlementCorrelation, SettlementRail,
    },
    rules::AccountRules,
};
use clams_ledger::{AssetId, ConnectionId, DateTime, Utc};
use clams_reports::{
    InputCoverage, ReportCoverage, ReportStatus,
    journal_entries::{CsvError, JournalCsvEvidenceSummary, ReportError},
};
use clams_source::{
    DatasetKind, DecodedFact, DecodedRecord, EntityStatus, ExactAmount, NormalizeError, Timestamp,
    canonical_entity_id,
};
use clams_storage_sqlite::api::{PublishedGeneration, StorageError};
use thiserror::Error;
use uuid::Uuid;

use crate::{CancellationToken, Engine};

mod journal_sink;
pub(crate) use journal_sink::{DirectJournals, PushJournal};
mod lightning_lineage;
mod lightning_nwc;
mod lightning_reason;
mod liquid_reason_text;
mod managed_balance;
mod statement;
pub(crate) use statement::policy_network;
mod unit_issue;

pub(crate) mod bitcoin;
pub use bitcoin::BitcoinArchiveOptions;

mod model;
pub use model::JournalCsvReceipt;

pub(crate) mod process;
mod process_bitcoin;
mod process_liquid;
pub use process::{
    JournalSource, JournalSourceCoverage, JournalSourceOutcome, JournalSourcePending,
    JournalSourceStatus, ProcessJournalsReceipt, ProcessJournalsRequest, ProcessPublicationStatus,
};

mod archived_model;
pub(crate) use archived_model::ScopedArchiveProfile;
pub(crate) use archived_model::{
    ArchivedJournalIssue, ArchivedJournalIssueKind, ArchivedLightningOptions,
    ArchivedLightningProjection, OfflineDecodeError,
};
mod archived_issue;
pub(crate) mod observed_payment_part;
use archived_issue::archived_issue_detail;
pub mod issue_detail;
use issue_detail::ArchivedIssueAuthority;

pub(crate) mod lightning_units;
mod settlement_record;
use settlement_record::{ArchivedSettlementFact, ArchivedSettlementRecord, ArchivedSettlementRole};

mod lnd_bitcoin_archive;
pub(crate) use lnd_bitcoin_archive::decode_lnd_native_transaction;

mod error;
pub use error::{JournalGenerationError, ProjectionError};

mod decode;
use decode::{
    canonical_journal_origin, observation_included, project_decoded_lightning_with_origin,
};

pub(crate) mod lightning;
use lightning::{
    collect_lightning_outcomes, invoice_correlation, observation_label, payment_correlation,
    project_forward, project_invoice, project_onchain_invoice_skip, project_payment,
};
pub(crate) use lightning_nwc::{
    nwc_correlation_key, settled_nwc_invoice_network, settled_nwc_payment_network,
};
use lightning_nwc::{settled_nwc_invoice, settled_nwc_payment};

mod archive_materialization;

mod code_version;
pub(crate) mod dirty;

mod artifact_selection;

pub(crate) mod csv_evidence;

pub(crate) mod file_publish;

mod validation;
pub(crate) use validation::effective_artifact_report_coverage;

mod settlements;
use settlements::failed_projection;

pub(crate) use archived_model::ArchivedSourceBinding;

