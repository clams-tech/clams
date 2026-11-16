#![doc = r" What one render call hands a report plugin: the tax year, currency, cost methods, options, each network's gain rows labelled with the manifest's holding-period terms, and an optional Clams receipt."]

use clams_ledger::{Amount, DateTime, ReportStatus, Utc};
use clams_lots::{Basis, CostMethod, MatchedBy, Settlement};
use clams_reports::realized_gains::{DisposalLeg, ProceedsValue, SignedAmount, SignedGain};
use clams_reports::tax_year::TaxYear;

use super::wit;
use crate::manifest::PluginOption;

mod lower;

#[doc = r" The acquisition lot a row's units came from."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportAcquisition {
    #[doc = r" The lot's identity."]
    pub id: String,
    #[doc = r" When the lot was acquired."]
    pub acquired_at: DateTime<Utc>,
}

#[doc = r" The units one disposal leg took from one acquisition lot or from a pooled position."]
#[derive(Clone, Debug)]
pub struct ReportRow {
    #[doc = r" The disposal's identity, shared by its rows."]
    pub disposal_id: String,
    #[doc = r" The acquisition lot; `None` for a pooled row, which has no holding period."]
    pub acquisition: Option<ReportAcquisition>,
    #[doc = r" The bitcoin taken, in millisatoshis."]
    pub quantity_msat: u64,
    #[doc = r" When the disposal happened."]
    pub disposed_at: DateTime<Utc>,
    #[doc = r" Principal or fee."]
    pub leg: DisposalLeg,
    #[doc = r" The allocated proceeds, known or unknown."]
    pub proceeds: ProceedsValue,
    #[doc = r" The cost basis, known or unknown."]
    pub cost_basis: Basis,
    #[doc = r" The gain or loss, present only when basis and proceeds are known."]
    pub gain: Option<SignedGain>,
    #[doc = r" The row's stable status name, such as `complete` or `missing_rate`."]
    pub status: String,
    #[doc = r" Whether the row's cost is final or can still change."]
    pub settlement: Settlement,
    #[doc = r" What matched the row's units to the disposal."]
    pub matched_by: MatchedBy,
    #[doc = r" When the user recorded the designation that matched the row; `None` unless"]
    #[doc = r" `matched_by` is a designation."]
    pub designated_at: Option<DateTime<Utc>>,
    #[doc = r" The connections whose owned bitcoin the disposal spent, in id order."]
    pub connections: Vec<ReportConnection>,
    #[doc = r" The part of the row's loss the policy disallows, already carried into the replacement"]
    #[doc = r" lot's basis; `None` when none is."]
    pub disallowed_loss: Option<Amount>,
}

#[doc = r" A connection of the book, as a report plugin sees it."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportConnection {
    #[doc = r" The connection's id."]
    pub id: String,
    #[doc = r" The connection's label."]
    pub label: String,
}

#[doc = r" One source network's gains for the tax year."]
#[derive(Clone, Debug)]
pub struct ReportNetwork {
    #[doc = r" The source network."]
    pub network: String,
    #[doc = r" The pool's overall status."]
    pub status: ReportStatus,
    #[doc = r" The rows, in causal order."]
    pub rows: Vec<ReportRow>,
}

#[doc = r" A Clams receipt for one plugin and tax year: the signed message and its minisign signature."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportReceipt {
    #[doc = r" The signed message text."]
    pub message: Vec<u8>,
    #[doc = r" The minisign signature file text."]
    pub signature: Vec<u8>,
}

#[doc = r" The complete input of one render call. The plugin sees exactly these facts, with each row's"]
#[doc = r" holding-period term added from its manifest."]
#[derive(Clone, Debug)]
pub struct ReportRequest {
    #[doc = r" The reported tax year and its time zone."]
    pub tax_year: TaxYear,
    #[doc = r" The report currency's code."]
    pub currency: String,
    #[doc = r" The fractional digits of every known amount."]
    pub precision: u8,
    #[doc = r" The cost method of each gains policy in force during the tax year, in time order."]
    pub cost_methods: Vec<CostMethod>,
    #[doc = r" The plugin's options with their values, validated against its manifest."]
    pub options: Vec<PluginOption>,
    #[doc = r" Each network's gains."]
    pub networks: Vec<ReportNetwork>,
    #[doc = r" The Clams receipt, when the plugin's manifest asks for one."]
    pub receipt: Option<ReportReceipt>,
}

fn signed(negative: bool, amount: Amount) -> wit::Amount {
    if negative {
        wit::Amount::Known(format!("-{amount}"))
    } else {
        wit::Amount::Known(amount.to_string())
    }
}

fn proceeds(value: &ProceedsValue) -> wit::Amount {
    match value {
        ProceedsValue::Known(SignedAmount::NonNegative(amount)) => signed(false, *amount),
        ProceedsValue::Known(SignedAmount::Negative(amount)) => signed(true, *amount),
        ProceedsValue::Unknown { .. } => wit::Amount::Unknown,
    }
}

fn basis(value: &Basis) -> wit::Amount {
    match value {
        Basis::Known(amount) => signed(false, *amount),
        Basis::Unknown { .. } => wit::Amount::Unknown,
    }
}

fn gain(value: Option<SignedGain>) -> wit::Amount {
    match value {
        Some(SignedGain::Gain(amount)) => signed(false, amount),
        Some(SignedGain::Loss(amount)) => signed(true, amount),
        None => wit::Amount::Unknown,
    }
}

pub(super) const fn status(status: ReportStatus) -> wit::ReportStatus {
    match status {
        ReportStatus::Complete => wit::ReportStatus::Complete,
        ReportStatus::Incomplete => wit::ReportStatus::Incomplete,
        ReportStatus::Unknown => wit::ReportStatus::Unknown,
    }
}
