use super::*;

fn account(kind: &str) -> Account {
    Account {
        id: "acct-1".to_owned(),
        kind: kind.to_owned(),
        name: Some("Everyday".to_owned()),
    }
}

fn transaction(status: &str, amount_cents: i64) -> Transaction {
    Transaction {
        id: "txn-1".to_owned(),
        account_id: "acct-1".to_owned(),
        status: status.to_owned(),
        posted_at: 1_767_225_600,
        amount_cents,
        description: Some("Coffee".to_owned()),
    }
}

fn legs(outcome: Outcome) -> Vec<(String, &'static str, String)> {
    let Outcome::Activity(activity) = outcome else {
        return Vec::new();
    };
    activity
        .legs
        .into_iter()
        .map(|leg| {
            let target = match leg.target {
                Target::ManagedAccount(_) => "account",
                Target::Income(_) => "income",
                Target::Expense(_) => "expense",
                Target::Fee(_) | Target::TransferClearing(_) | Target::Unclassified(_) => "other",
            };
            let effect = match leg.effect {
                Effect::Increase => "increase",
                Effect::Decrease => "decrease",
            };
            (target.to_owned(), effect, leg.amount)
        })
        .collect()
}

#[test]
fn a_purchase_shrinks_a_checking_account_and_is_an_expense() -> Result<(), String> {
    let item = item(&[account("checking")], &transaction("posted", -450))?;
    assert_eq!(
        legs(item.outcome),
        vec![
            ("account".to_owned(), "decrease", "4.50".to_owned()),
            ("expense".to_owned(), "increase", "4.50".to_owned()),
        ],
        "purchase legs"
    );
    Ok(())
}

#[test]
fn a_card_purchase_grows_the_card_balance() -> Result<(), String> {
    let item = item(&[account("card")], &transaction("posted", -100_005))?;
    assert_eq!(
        legs(item.outcome),
        vec![
            ("account".to_owned(), "increase", "1000.05".to_owned()),
            ("expense".to_owned(), "increase", "1000.05".to_owned()),
        ],
        "card purchase legs"
    );
    Ok(())
}

#[test]
fn pending_is_kept_cancelled_deletes_and_remap_matches_sync() -> Result<(), String> {
    let pending = item(&[account("checking")], &transaction("pending", 2_500))?;
    assert!(
        matches!(pending.outcome, Outcome::ArchiveOnly),
        "pending is archive-only"
    );
    let cancelled = item(&[account("checking")], &transaction("cancelled", 2_500))?;
    assert!(
        matches!(cancelled.outcome, Outcome::Delete),
        "cancelled deletes"
    );
    let posted = item(&[account("savings")], &transaction("posted", 2_500))?;
    assert_eq!(
        legs(remap(&posted.record)?),
        legs(posted.outcome),
        "remap reproduces the synced outcome"
    );
    Ok(())
}

#[test]
fn a_transaction_for_an_unlisted_account_fails_the_page() {
    let refused = item(
        &[account("checking")],
        &Transaction {
            account_id: "acct-2".to_owned(),
            ..transaction("posted", 100)
        },
    );
    assert!(refused.is_err(), "an unknown account must fail");
}
