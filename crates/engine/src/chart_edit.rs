#![doc = r" User edits of the chart of accounts: add children, update metadata, and retire or unretire custom accounts."]

use clams_chart::{ChartError, DisplayLabelError, SemanticKeyError};
use clams_ledger::Revision;
use clams_ledger::{AccountId, ConnectionId};
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::catalogue::{
    AccountChildren, AccountRecord, AccountUpdate, NormalBalance,
};
use thiserror::Error;

mod apply;
mod plan;
mod read_chart;

pub(crate) use read_chart::read_chart;

#[doc = r" A new custom account."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NewAccount {
    #[doc = r" Stable ledger identity chosen by the caller; postings will reference it forever."]
    pub id: AccountId,
    #[doc = r" Unique machine-readable key; it cannot be edited later."]
    pub key: String,
    #[doc = r" Human label, unique among siblings."]
    pub label: String,
    #[doc = r" Optional account description shown by applications."]
    pub description: Option<String>,
    #[doc = r" Explicit normal balance for contra accounts, or `None` for the conventional side."]
    pub normal_balance: Option<NormalBalance>,
    #[doc = r" Required existing parent; classification is inherited from it."]
    pub parent_id: AccountId,
    #[doc = r" Sibling display order; ties break by account identity."]
    pub order: i64,
}

impl NewAccount {
    #[doc = r" Creates a new custom account definition with optional description and conventional normal balance."]
    #[must_use]
    pub fn new(
        id: AccountId,
        key: impl Into<String>,
        label: impl Into<String>,
        parent_id: AccountId,
        order: i64,
    ) -> Self {
        Self {
            id,
            key: key.into(),
            label: label.into(),
            description: None,
            normal_balance: None,
            parent_id,
            order,
        }
    }

    #[doc = r" Sets the optional account description."]
    #[must_use]
    pub fn with_description(mut self, description: Option<String>) -> Self {
        self.description = description;
        self
    }

    #[doc = r" Sets an explicit contra normal balance."]
    #[must_use]
    pub const fn with_normal_balance(mut self, normal_balance: Option<NormalBalance>) -> Self {
        self.normal_balance = normal_balance;
        self
    }
}

#[doc = r" One edit of the chart."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ChartEdit {
    #[doc = r" Adds a custom account; the identity and the semantic key must be unused."]
    Add(NewAccount),
    #[doc = r" Changes only supplied label and description metadata, never account ancestry."]
    Update(AccountUpdate),
    #[doc = r" Retires a custom account: it leaves the live chart but keeps its identity,"]
    #[doc = r" label and posting history resolvable as a retained historical account."]
    Retire {
        #[doc = r" Account to retire."]
        id: AccountId,
        #[doc = r" Whether children block the retirement or move to the retired account's parent."]
        children: AccountChildren,
    },
    #[doc = r" Returns a retired custom account to the live chart under its live parent, with its"]
    #[doc = r" retained definition. Children a retirement moved to the parent stay there."]
    Unretire {
        #[doc = r" Retired account to return."]
        id: AccountId,
    },
}

#[doc = r" Result of a committed chart edit and its stated effect on published views."]
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct ChartEditOutcome {
    #[doc = r" Root revision after the commit."]
    pub revision: Revision,
    #[doc = r" The account as stored after the edit, or `None` after a retirement."]
    pub account: Option<AccountRecord>,
    #[doc = r" Whether the active journal generation is now stale and must be reprocessed"]
    #[doc = r" before effective reports can be read."]
    pub journals_need_reprocessing: bool,
}

#[doc = r" Failure to plan or commit a chart edit."]
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum ChartEditError {
    #[doc = r" The semantic key is not a valid key."]
    #[error("invalid account key: {0}")]
    InvalidKey(#[source] SemanticKeyError),
    #[doc = r" The label is not a valid display label."]
    #[error("invalid account label: {0}")]
    InvalidLabel(#[source] DisplayLabelError),
    #[doc = r" The proposed chart would break a chart invariant, such as a duplicate key,"]
    #[doc = r" missing parent, kind mismatch, cycle or excessive depth."]
    #[error("the edit would make the chart invalid: {0}")]
    InvalidChart(#[source] ChartError),
    #[doc = r" An account with this identity is already live."]
    #[error("account {0} already exists")]
    AccountExists(AccountId),
    #[doc = r" The identity belonged to a retired account; identities are never reused."]
    #[error("account {0} was retired and its identity cannot be reused")]
    AccountRetired(AccountId),
    #[doc = r" No live account has this identity."]
    #[error("account {0} does not exist")]
    UnknownAccount(AccountId),
    #[doc = r" System accounts are required by journal rules and cannot be retired."]
    #[error("account {0} is a system account and cannot be retired")]
    SystemAccountRetained(AccountId),
    #[doc = r" Root accounts define the fixed classification chart and cannot be retired."]
    #[error("account {0} is a root account and cannot be retired")]
    RootAccountRetained(AccountId),
    #[doc = r" The account to unretire is live."]
    #[error("account {0} is not retired")]
    NotRetired(AccountId),
    #[doc = r" Only custom subaccounts return from retirement."]
    #[error("account {0} is not a custom subaccount, so it cannot be unretired")]
    NotCustom(AccountId),
    #[doc = r" The retired account's parent is retired too, so the account has no live place."]
    #[error(
        "account {account} cannot be unretired while its parent {parent} is retired; unretire the parent first"
    )]
    ParentRetired {
        #[doc = r" Account the edit would unretire."]
        account: AccountId,
        #[doc = r" Its retired parent."]
        parent: AccountId,
    },
    #[doc = r" The account still has children and the edit did not ask to move them."]
    #[error("account {0} still has child accounts")]
    HasChildren(AccountId),
    #[doc = r" A connection policy books unknown-counterparty receipts or sends to the account,"]
    #[doc = r" so retiring it would leave that connection's journals unprocessable."]
    #[error(
        "account {account} is an unknown-counterparty account of connection {connection}; set that connection's policy to another account, then retire it"
    )]
    AccountInPolicy {
        #[doc = r" Account the edit would retire."]
        account: AccountId,
        #[doc = r" Connection whose policy names the account."]
        connection: ConnectionId,
    },
    #[doc = r" Storage rejected the edit, including sibling-label clashes."]
    #[error(transparent)]
    Storage(#[from] StorageError),
}

