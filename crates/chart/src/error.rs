#![doc = r" Chart, key, label and standard account errors."]

use clams_ledger::AccountId;
use thiserror::Error;

use crate::{AccountKind, NormalBalance, SemanticKey};

#[doc = r" An error returned while validating a semantic account key."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SemanticKeyError {
    #[doc = r" The key is empty."]
    #[error("semantic key must not be empty")]
    Empty,
    #[doc = r" The key has leading or trailing whitespace."]
    #[error("semantic key must not have leading or trailing whitespace")]
    Untrimmed,
    #[doc = r" The key exceeds the documented byte limit."]
    #[error("semantic key must not exceed {max} bytes (got {length})")]
    TooLong {
        #[doc = r" The supplied byte length."]
        length: usize,
        #[doc = r" The maximum byte length."]
        max: usize,
    },
    #[doc = r" The key does not follow the documented machine-readable grammar."]
    #[error(
        "semantic key must begin with a lowercase letter and use lowercase alphanumeric segments separated by single '.', '-', or '_' characters"
    )]
    InvalidFormat,
}

#[doc = r" An error returned while validating a human-readable account label."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum DisplayLabelError {
    #[doc = r" The label is empty or consists only of whitespace."]
    #[error("display label must not be empty")]
    Empty,
    #[doc = r" The label has leading or trailing whitespace."]
    #[error("display label must not have leading or trailing whitespace")]
    Untrimmed,
    #[doc = r" The label contains a Unicode control character."]
    #[error("display label must not contain control characters")]
    ControlCharacter,
    #[doc = r" The label exceeds the documented character limit."]
    #[error("display label must not exceed {max} characters (got {length})")]
    TooLong {
        #[doc = r" The supplied Unicode scalar-value count."]
        length: usize,
        #[doc = r" The maximum Unicode scalar-value count."]
        max: usize,
    },
}

#[doc = r" An error returned when account definitions do not form a valid chart."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ChartError {
    #[doc = r" Two account definitions use the same ledger identifier."]
    #[error("duplicate account id {id}")]
    DuplicateId {
        #[doc = r" The repeated identifier."]
        id: AccountId,
    },
    #[doc = r" Two account definitions use the same semantic key."]
    #[error("duplicate semantic key '{key}'")]
    DuplicateKey {
        #[doc = r" The repeated key."]
        key: SemanticKey,
    },
    #[doc = r" An account refers to a parent absent from the chart."]
    #[error("account {account_id} refers to missing parent {parent_id}")]
    MissingParent {
        #[doc = r" The account containing the reference."]
        account_id: AccountId,
        #[doc = r" The absent parent identifier."]
        parent_id: AccountId,
    },
    #[doc = r" A parent link crosses accounting kinds."]
    #[error(
        "account {account_id} has kind {}, but parent {parent_id} has kind {}",
        .account_kind.as_str(),
        .parent_kind.as_str()
    )]
    KindMismatch {
        #[doc = r" The child account identifier."]
        account_id: AccountId,
        #[doc = r" The child's kind."]
        account_kind: AccountKind,
        #[doc = r" The parent account identifier."]
        parent_id: AccountId,
        #[doc = r" The parent's kind."]
        parent_kind: AccountKind,
    },
    #[doc = r" Parent links form a cycle."]
    #[error("account ancestry contains a cycle at {account_id}")]
    Cycle {
        #[doc = r" An account in the cycle."]
        account_id: AccountId,
    },
    #[doc = r" An ancestry path exceeds the chart's depth bound."]
    #[error("account {account_id} has depth {depth}, exceeding the maximum depth of {max_depth}")]
    DepthExceeded {
        #[doc = r" The account whose ancestry exceeded the bound."]
        account_id: AccountId,
        #[doc = r" The observed number of parent edges when validation stopped."]
        depth: usize,
        #[doc = r" The maximum permitted number of parent edges."]
        max_depth: usize,
    },
}

#[doc = r" A required fixed account is absent from a supplied chart snapshot."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("required standard account {account_id} ({expected_key}) is absent from the chart")]
pub struct MissingStandardAccountError {
    #[doc = r" The fixed standard account identifier that is absent."]
    pub account_id: AccountId,
    #[doc = r" The account's expected stable semantic key."]
    pub expected_key: &'static str,
}

fn parent_label(parent: Option<&AccountId>) -> String {
    parent.map_or_else(|| "none".to_owned(), ToString::to_string)
}

#[doc = r" A fixed standard account ID has an unexpected semantic definition."]
#[doc = r""]
#[doc = r" Display labels and provenance are intentionally absent: applications may"]
#[doc = r" localize labels or retain their own provenance without changing the"]
#[doc = r" account's stable accounting meaning."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error(
    "standard account {account_id} is defined as key '{actual_key}', kind {}, normal balance {}, parent {}; expected key '{expected_key}', kind {}, normal balance {}, parent {}",
    .actual_kind.as_str(),
    .actual_normal_balance.as_str(),
    parent_label(.actual_parent.as_ref()),
    .expected_kind.as_str(),
    .expected_normal_balance.as_str(),
    parent_label(.expected_parent.as_ref())
)]
pub struct StandardAccountDefinitionError {
    #[doc = r" The fixed standard account identifier with the invalid definition."]
    pub account_id: AccountId,
    #[doc = r" The expected stable semantic key."]
    pub expected_key: &'static str,
    #[doc = r" The chart's actual semantic key."]
    pub actual_key: String,
    #[doc = r" The expected accounting kind."]
    pub expected_kind: AccountKind,
    #[doc = r" The chart's actual accounting kind."]
    pub actual_kind: AccountKind,
    #[doc = r" The expected normal balance."]
    pub expected_normal_balance: NormalBalance,
    #[doc = r" The chart's actual normal balance."]
    pub actual_normal_balance: NormalBalance,
    #[doc = r" The fixed parent in the standard chart hierarchy."]
    pub expected_parent: Option<AccountId>,
    #[doc = r" The chart's actual parent account."]
    pub actual_parent: Option<AccountId>,
}

#[doc = r" A supplied chart does not contain a required standard account definition."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum StandardAccountError {
    #[doc = r" A required fixed account is absent."]
    #[error(transparent)]
    Missing(#[from] MissingStandardAccountError),
    #[doc = r" A fixed account ID has different stable semantics."]
    #[error(transparent)]
    Definition(#[from] StandardAccountDefinitionError),
}
