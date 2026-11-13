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
                    kind: AccountKind::from(account.kind()),
                    normal_balance: normal_balance(account.normal_balance()),
                    origin: account_origin(account.provenance()),
                    parent_id: account.parent_id(),
                    order: i64::try_from(index).map_err(StorageError::invalid_because(
                        "standard account display order is not representable",
                    ))?,
                })
            })
            .collect()
    }
}

const fn normal_balance(value: clams_chart::NormalBalance) -> NormalBalance {
    match value {
        clams_chart::NormalBalance::Debit => NormalBalance::Debit,
        clams_chart::NormalBalance::Credit => NormalBalance::Credit,
    }
}

const fn account_origin(value: Provenance) -> AccountOrigin {
    match value {
        Provenance::System => AccountOrigin::System,
        Provenance::Custom => AccountOrigin::Custom,
    }
}
