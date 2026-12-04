#![doc = "Converts the standard chart into ordered application account definitions."]

use clams_chart::{Provenance, StandardAccount, StandardChartVersion};

use super::{AccountDefinition, AccountKind, AccountOrigin, NormalBalance, StorageError};

impl AccountDefinition {
    #[doc = "Builds the ordered account definitions for the requested standard chart version."]
    #[doc = "# Errors"]
    #[doc = "Returns an error if a standard identity is absent or its display order is not representable."]
    pub fn standard_chart(version: StandardChartVersion) -> Result<Vec<Self>, StorageError> {
        let chart = clams_chart::standard_chart(version);
        StandardAccount::ALL
            .into_iter()
            .enumerate()
            .map(|(index, standard)| {
                let account = chart.get(standard.id()).ok_or_else(|| {
                    StorageError::InvalidInput(
                        "every standard account must exist in its chart".into(),
                    )
                })?;
                Ok(Self {
                    id: account.id(),
                    key: account.key().as_str().to_owned(),
                    label: account.label().as_str().to_owned(),
                    description: None,
                    kind: AccountKind::try_from(account.kind())?,
                    normal_balance: normal_balance(account.normal_balance())?,
                    origin: account_origin(account.provenance())?,
                    parent_id: account.parent_id(),
                    order: i64::try_from(index).map_err(StorageError::invalid_because(
                        "standard account display order is not representable",
                    ))?,
                })
            })
            .collect()
    }
}

fn normal_balance(value: clams_chart::NormalBalance) -> Result<NormalBalance, StorageError> {
    match value {
        clams_chart::NormalBalance::Debit => Ok(NormalBalance::Debit),
        clams_chart::NormalBalance::Credit => Ok(NormalBalance::Credit),
        _ => Err(StorageError::InvalidInput(format!(
            "unsupported standard account normal balance: {}",
            value.as_str()
        ))),
    }
}

fn account_origin(value: Provenance) -> Result<AccountOrigin, StorageError> {
    match value {
        Provenance::System => Ok(AccountOrigin::System),
        Provenance::Custom => Ok(AccountOrigin::Custom),
        _ => Err(StorageError::InvalidInput(
            "unsupported standard account provenance".into(),
        )),
    }
}
