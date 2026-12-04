#![doc = r" Account definitions, kinds and catalogue size bounds."]

use super::{
    AccountId, Deserialize, Revision, Serialize, StorageError, account_id, invalid,
    optional_account_id, required_option, revision,
};

mod standard;

#[doc = r" Maximum accounts in one application chart; bounds whole-graph validation."]
pub const MAX_CATALOGUE_ACCOUNTS: usize = 10_000;
#[doc = r" Maximum changes in one atomic catalogue operation."]
pub const MAX_CATALOGUE_CHANGES: usize = 1_000;
#[doc = r" Maximum complete request encoding, checked before hashing or persistence."]
pub const MAX_CATALOGUE_BYTES: usize = 4 * 1024 * 1024;

#[doc = r" Persisted account classification."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountKind {
    #[doc = r" Balance-sheet account classified as an asset."]
    Asset,
    #[doc = r" Records obligations classified as liabilities."]
    Liability,
    #[doc = r" Records contributed or retained owner equity."]
    Equity,
    #[doc = r" Classifies recognized income activity."]
    Income,
    #[doc = r" Classifies recognized expense activity."]
    Expense,
}
#[doc = r" Normal balance of an account, including contra accounts."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NormalBalance {
    #[doc = r" Debit increases the account's normal balance."]
    Debit,
    #[doc = r" Credit increases the account's normal balance."]
    Credit,
}
impl AccountKind {
    #[doc = r" Returns the matching pure chart classification."]
    #[must_use]
    pub const fn to_chart(self) -> clams_chart::AccountKind {
        match self {
            Self::Asset => clams_chart::AccountKind::Asset,
            Self::Liability => clams_chart::AccountKind::Liability,
            Self::Equity => clams_chart::AccountKind::Equity,
            Self::Income => clams_chart::AccountKind::Income,
            Self::Expense => clams_chart::AccountKind::Expense,
        }
    }

    #[doc = r" Returns the chart's conventional normal balance for this classification."]
    #[must_use]
    pub const fn conventional_normal_balance(self) -> NormalBalance {
        if matches!(
            self.to_chart().conventional_normal_balance(),
            clams_chart::NormalBalance::Debit
        ) {
            NormalBalance::Debit
        } else {
            NormalBalance::Credit
        }
    }
}

impl TryFrom<clams_chart::AccountKind> for AccountKind {
    type Error = StorageError;

    fn try_from(value: clams_chart::AccountKind) -> Result<Self, Self::Error> {
        match value {
            clams_chart::AccountKind::Asset => Ok(Self::Asset),
            clams_chart::AccountKind::Liability => Ok(Self::Liability),
            clams_chart::AccountKind::Equity => Ok(Self::Equity),
            clams_chart::AccountKind::Income => Ok(Self::Income),
            clams_chart::AccountKind::Expense => Ok(Self::Expense),
            _ => Err(StorageError::InvalidInput(format!(
                "unsupported chart account kind: {}",
                value.as_str()
            ))),
        }
    }
}

impl NormalBalance {
    #[doc = r" Returns the matching pure chart balance side."]
    #[must_use]
    pub const fn to_chart(self) -> clams_chart::NormalBalance {
        match self {
            Self::Debit => clams_chart::NormalBalance::Debit,
            Self::Credit => clams_chart::NormalBalance::Credit,
        }
    }
}

#[doc = r" Origin of an account definition, independent of editing policy."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountOrigin {
    #[doc = r" Definition supplied as part of the system chart."]
    System,
    #[doc = r" Definition supplied or customized by the application user."]
    Custom,
}
#[doc = r" Typed application definition referencing a ledger account identity."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct AccountDefinition {
    #[serde(with = "account_id")]
    #[doc = r" Stable ledger identity retained by postings even after catalogue deletion."]
    pub id: AccountId,
    #[doc = r" Stable semantic key used to identify this chart role."]
    pub key: String,
    #[doc = r" Human-readable account name shown by applications."]
    pub label: String,
    #[serde(deserialize_with = "required_option")]
    #[doc = "Optional descriptive account metadata, independent of accounting classification."]
    pub description: Option<String>,
    #[doc = r" Accounting classification used by chart and reporting policy."]
    pub kind: AccountKind,
    #[doc = r" Expected debit or credit balance for this account, including contra accounts."]
    pub normal_balance: NormalBalance,
    #[doc = r" Whether the definition is system-managed or user-customized."]
    pub origin: AccountOrigin,
    #[serde(deserialize_with = "optional_account_id::deserialize")]
    #[doc = r" Optional parent identity in the validated account hierarchy."]
    pub parent_id: Option<AccountId>,
    #[doc = r" Caller-owned sibling/display order; ties break by account identity."]
    pub order: i64,
}

impl Serialize for AccountDefinition {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut record = serializer.serialize_struct("AccountDefinition", 9)?;
        record.serialize_field("id", &self.id.to_string())?;
        record.serialize_field("key", &self.key)?;
        record.serialize_field("label", &self.label)?;
        record.serialize_field("description", &self.description)?;
        record.serialize_field("kind", &self.kind)?;
        record.serialize_field("normal_balance", &self.normal_balance)?;
        record.serialize_field("origin", &self.origin)?;
        record.serialize_field("parent_id", &self.parent_id.map(|id| id.to_string()))?;
        record.serialize_field("order", &self.order)?;
        record.end()
    }
}

#[doc = "An explicit replacement or removal of an account's description."]
#[non_exhaustive]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum AccountDescriptionEdit {
    #[doc = "Replace the description with the supplied text."]
    Set(String),
    #[doc = "Remove the description."]
    Clear,
}

#[doc = "Metadata-only edits to one account; structural fields cannot be changed."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AccountUpdate {
    #[serde(with = "account_id")]
    #[doc = "The live account identity whose metadata is updated."]
    pub id: AccountId,
    #[doc = "A replacement label; omitted leaves the committed label unchanged."]
    pub label: Option<String>,
    #[doc = "A description edit; omitted leaves the committed description unchanged."]
    pub description: Option<AccountDescriptionEdit>,
}

impl AccountUpdate {
    #[doc = "Validates that an update edits metadata and has a valid replacement label."]
    #[doc = "# Errors"]
    #[doc = "Rejects an empty update or a replacement label invalid under the chart's label contract."]
    pub fn validate(&self) -> Result<(), StorageError> {
        if self.label.is_none() && self.description.is_none() {
            return Err(invalid("account update must change a label or description"));
        }
        if let Some(label) = &self.label {
            clams_chart::DisplayLabel::new(label).map_err(|error| invalid(error.to_string()))?;
        }
        Ok(())
    }
}
#[doc = r" Definition and revision."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct AccountRecord {
    #[doc = r" Current typed definition for the immutable ledger account identity."]
    pub definition: AccountDefinition,
    #[doc = r" Positive per-account revision, advanced by each replacement."]
    pub revision: Revision,
}
impl AccountDefinition {
    #[doc = r" Converts into the existing pure chart type and validates field invariants."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid-input errors when the semantic key or display label violates chart field rules."]
    pub fn to_chart_account(&self) -> Result<clams_chart::Account, StorageError> {
        let kind = self.kind.to_chart();
        let balance = self.normal_balance.to_chart();
        let provenance = match self.origin {
            AccountOrigin::System => clams_chart::Provenance::System,
            AccountOrigin::Custom => clams_chart::Provenance::Custom,
        };
        Ok(clams_chart::Account::new(
            self.id,
            clams_chart::SemanticKey::new(&self.key).map_err(|e| invalid(e.to_string()))?,
            clams_chart::DisplayLabel::new(&self.label).map_err(|e| invalid(e.to_string()))?,
            kind,
            balance,
            provenance,
            self.parent_id,
        ))
    }
}
impl AccountRecord {
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid-input errors for an invalid account definition or a zero/out-of-range revision."]
    pub fn validate(&self) -> Result<(), StorageError> {
        self.definition.to_chart_account()?;
        revision(self.revision)
    }
}
