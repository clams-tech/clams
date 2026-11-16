#![doc = r" Account balances report rows and quantities."]

use crate::{AssetMetadata, ConnectionMetadata};
use chrono::{DateTime, Utc};
use clams_chart::Account;
use clams_ledger::{
    Amount, Instrument,
    balances::{BalanceOrigin, BalanceStatus, JournalCoverage, NetBalance},
};

#[doc = r" Exact observed quantities; opening stock is separate from gross movements."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BalanceQuantities {
    pub(super) movement_debits: Amount,
    pub(super) movement_credits: Amount,
    pub(super) opening: Option<NetBalance>,
    pub(super) observed_net: NetBalance,
}
impl BalanceQuantities {
    #[doc = r" Returns gross debit movements within the projection interval."]
    #[must_use]
    pub const fn movement_debits(self) -> Amount {
        self.movement_debits
    }
    #[doc = r" Returns gross credit movements within the projection interval."]
    #[must_use]
    pub const fn movement_credits(self) -> Amount {
        self.movement_credits
    }
    #[doc = r" Returns opening stock, absent when the starting basis is unknown."]
    #[must_use]
    pub const fn opening(self) -> Option<NetBalance> {
        self.opening
    }
    #[doc = r" Returns the observed net, with its actual side independent of normal side."]
    #[must_use]
    pub const fn observed_net(self) -> NetBalance {
        self.observed_net
    }
}

#[doc = r" One direct connection or instrument alternative; never add this to consolidated quantities."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountConnectionRow {
    pub(super) connection: ConnectionMetadata,
    pub(super) instrument: Option<Instrument>,
    pub(super) instrument_label: Option<String>,
    pub(super) quantities: BalanceQuantities,
}
impl AccountConnectionRow {
    #[doc = r" Returns the connection display metadata, including deletion state."]
    #[must_use]
    pub const fn connection(&self) -> &ConnectionMetadata {
        &self.connection
    }
    #[doc = r" Returns the instrument of an instrument breakdown row; `None` for a connection row."]
    #[must_use]
    pub const fn instrument(&self) -> Option<&Instrument> {
        self.instrument.as_ref()
    }
    #[doc = r" Returns the source's label for this row's instrument, when it reported one."]
    #[must_use]
    pub fn instrument_label(&self) -> Option<&str> {
        self.instrument_label.as_deref()
    }
    #[doc = r" Returns the direct account quantities attributable to this connection or instrument."]
    #[must_use]
    pub const fn quantities(&self) -> BalanceQuantities {
        self.quantities
    }
}

#[doc = r" One asset's distinct direct quantities and inclusive subtree rollup."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountAssetRow {
    pub(super) asset: AssetMetadata,
    pub(super) direct: Option<BalanceQuantities>,
    pub(super) subtree: BalanceQuantities,
    pub(super) connections: Vec<AccountConnectionRow>,
}
impl AccountAssetRow {
    #[doc = r" Returns explicit asset identity, code, unit and precision."]
    #[must_use]
    pub const fn asset(&self) -> &AssetMetadata {
        &self.asset
    }
    #[doc = r" Returns direct quantities, or `None` when no direct key was observed."]
    #[doc = r""]
    #[doc = r" Absence does not independently establish a known zero position."]
    #[must_use]
    pub const fn direct(&self) -> Option<BalanceQuantities> {
        self.direct
    }
    #[doc = r" Returns this account plus all descendants, without normal-side flipping."]
    #[doc = r""]
    #[doc = r" This inclusive rollup must not be added to its direct quantities or to"]
    #[doc = r" descendants' rollups."]
    #[must_use]
    pub const fn subtree(&self) -> BalanceQuantities {
        self.subtree
    }
    #[doc = r" Returns direct connection or instrument alternatives in connection then instrument order."]
    #[doc = r""]
    #[doc = r" These do not include descendants and must not be added to `direct` or"]
    #[doc = r" `subtree`. Empty when connection breakdown was omitted."]
    #[must_use]
    pub fn connections(&self) -> &[AccountConnectionRow] {
        &self.connections
    }
}

#[doc = r" Flat account row, retaining chart identity and parent links without nesting."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountBalanceRow {
    pub(super) account: Account,
    pub(super) assets: Vec<AccountAssetRow>,
}
impl AccountBalanceRow {
    #[doc = r" Returns the authoritative chart account, including parent and normal side."]
    #[must_use]
    pub const fn account(&self) -> &Account {
        &self.account
    }
    #[doc = r" Returns sparse quantities in asset-ID order."]
    #[doc = r""]
    #[doc = r" An empty slice means no entries were observed in this subtree; it does"]
    #[doc = r" not independently prove a zero closing balance."]
    #[must_use]
    pub fn assets(&self) -> &[AccountAssetRow] {
        &self.assets
    }
}

#[doc = r" Flat hierarchical projection preserving the ledger's completeness assertions."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountBalancesReport {
    pub(super) as_of: DateTime<Utc>,
    pub(super) origin: BalanceOrigin,
    pub(super) coverage: JournalCoverage,
    pub(super) status: BalanceStatus,
    pub(super) connection_breakdown: super::ConnectionBreakdown,
    pub(super) accounts: Vec<AccountBalanceRow>,
}
impl AccountBalancesReport {
    #[doc = r" Returns the unchanged inclusive cutoff."]
    #[must_use]
    pub const fn as_of(&self) -> DateTime<Utc> {
        self.as_of
    }
    #[doc = r" Returns unchanged starting-position provenance."]
    #[must_use]
    pub const fn origin(&self) -> &BalanceOrigin {
        &self.origin
    }
    #[doc = r" Returns the unchanged coverage assertion."]
    #[must_use]
    pub const fn coverage(&self) -> JournalCoverage {
        self.coverage
    }
    #[doc = r" Returns the unchanged completeness status."]
    #[must_use]
    pub const fn status(&self) -> BalanceStatus {
        self.status
    }
    #[doc = r" Returns whether direct connection alternatives were requested."]
    #[must_use]
    pub const fn connection_breakdown(&self) -> super::ConnectionBreakdown {
        self.connection_breakdown
    }
    #[doc = r" Returns every chart account in semantic-key order, including empty rows."]
    #[must_use]
    pub fn accounts(&self) -> &[AccountBalanceRow] {
        &self.accounts
    }
    #[doc = r" Returns rows as absolute closing positions only for complete projections."]
    #[must_use]
    pub fn closing_accounts(&self) -> Option<&[AccountBalanceRow]> {
        (self.status == BalanceStatus::Complete).then_some(self.accounts.as_slice())
    }
}
