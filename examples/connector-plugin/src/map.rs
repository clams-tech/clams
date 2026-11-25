#![doc = r" Maps Example Bank accounts and transactions to what Clams journals: managed accounts and balanced two-leg activities."]

use serde::{Deserialize, Serialize};

use crate::api::{Account, Transaction};
use crate::bindings::exports::clams::connector::connector::{
    AccountKind, AccountTarget, Activity, Effect, Item, Leg, ManagedAccount, Outcome, Target,
};

#[doc = r" The catalogue code of every activity's asset."]
const USD: &str = "USD";

#[doc = r" What the plugin stores with each transaction: everything [`remap`] needs, so a new mapping"]
#[doc = r" never refetches."]
#[derive(Deserialize, Serialize)]
struct Record {
    account: Account,
    transaction: Transaction,
}

#[doc = r" A debit or a credit; which one grows a target depends on the target."]
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Debit,
    Credit,
}

#[doc = r" Cards are credit accounts (liabilities); every other kind is a deposit account (an asset)."]
fn kind(account: &Account) -> AccountKind {
    if account.kind == "card" {
        AccountKind::Credit
    } else {
        AccountKind::Deposit
    }
}

#[doc = r" The managed account Clams keeps a balance for."]
pub(crate) fn account(account: &Account) -> ManagedAccount {
    ManagedAccount {
        provider_key: account.id.clone(),
        kind: kind(account),
        label: account.name.clone(),
    }
}

#[doc = r" One stored item: the transaction's id, its record, and its outcome."]
pub(crate) fn item(accounts: &[Account], transaction: &Transaction) -> Result<Item, String> {
    let account = accounts
        .iter()
        .find(|account| account.id == transaction.account_id)
        .ok_or_else(|| {
            format!(
                "transaction {} names account {}, which Example Bank did not list",
                transaction.id, transaction.account_id
            )
        })?;
    let record = Record {
        account: account.clone(),
        transaction: transaction.clone(),
    };
    Ok(Item {
        provider_id: transaction.id.clone(),
        record: serde_json::to_vec(&record).map_err(|error| error.to_string())?,
        outcome: outcome(&record),
    })
}

#[doc = r" Maps a stored record again with the current mapping."]
pub(crate) fn remap(record: &[u8]) -> Result<Outcome, String> {
    let record: Record = serde_json::from_slice(record)
        .map_err(|error| format!("the stored record is not this plugin's format: {error}"))?;
    Ok(outcome(&record))
}

#[doc = r" Posted transactions become activities; pending ones are kept without journaling until they"]
#[doc = r" post; cancelled ones delete whatever an earlier sync stored for them."]
fn outcome(record: &Record) -> Outcome {
    let transaction = &record.transaction;
    match transaction.status.as_str() {
        "posted" if transaction.amount_cents != 0 => {
            Outcome::Activity(activity(&record.account, transaction))
        }
        "cancelled" => Outcome::Delete,
        _ => Outcome::ArchiveOnly,
    }
}

#[doc = r" Money into the account is a debit to it and income; money out is a credit to it and an"]
#[doc = r" expense. A real plugin would recognise transfers between the user's own accounts and use"]
#[doc = r" `transfer-clearing` with a link key both sides share."]
fn activity(account: &Account, transaction: &Transaction) -> Activity {
    let account_side = if transaction.amount_cents > 0 {
        Side::Debit
    } else {
        Side::Credit
    };
    let kind = kind(account);
    let grows_on = match kind {
        AccountKind::Deposit => Side::Debit,
        AccountKind::Credit => Side::Credit,
    };
    let amount = cents_text(transaction.amount_cents.unsigned_abs());
    let managed = Leg {
        id: "account".to_owned(),
        target: Target::ManagedAccount(AccountTarget {
            provider_key: account.id.clone(),
            kind,
        }),
        effect: if account_side == grows_on {
            Effect::Increase
        } else {
            Effect::Decrease
        },
        amount: amount.clone(),
        instrument_ref: None,
    };
    let offset = Leg {
        id: "offset".to_owned(),
        target: match account_side {
            Side::Debit => Target::Income(None),
            Side::Credit => Target::Expense(None),
        },
        effect: Effect::Increase,
        amount,
        instrument_ref: None,
    };
    Activity {
        occurred_at_millis: transaction.posted_at.saturating_mul(1000),
        asset: USD.to_owned(),
        description: transaction.description.clone(),
        legs: vec![managed, offset],
    }
}

#[doc = r" Cents as a decimal at USD's two places: `1234` is `12.34`."]
fn cents_text(cents: u64) -> String {
    format!("{}.{:02}", cents / 100, cents % 100)
}

#[cfg(test)]
mod tests;
