#![doc = "Assembles two ledger entries by their fill reference and quarantines conflicting source identities."]

use super::{
    CustomAmountRole, CustomEvent, CustomMoney, CustomReviewReason, CustomRow, CustomRowOutcome,
    CustomTrade,
};
use crate::Timestamp;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[doc = "A signed ledger entry with its own explicit fee."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeLeg {
    pub(super) timestamp: Timestamp,
    pub(super) role: CustomAmountRole,
    pub(super) quantity: CustomMoney,
    pub(super) fee: CustomMoney,
}

pub(super) fn resolve(rows: &mut [CustomRow]) {
    let mut groups = BTreeMap::<String, Vec<&mut CustomRow>>::new();
    for row in rows {
        if let Some(id) = &row.source_id
            && row.outcome != CustomRowOutcome::Skipped
        {
            groups.entry(id.clone()).or_default().push(row);
        }
    }
    for (id, mut group) in groups {
        if assemble(&mut group) {
            continue;
        }
        match group.as_mut_slice() {
            [one] if matches!(one.outcome, CustomRowOutcome::TradeLeg(_)) => {
                one.outcome = CustomRowOutcome::Review(CustomReviewReason::IncompleteTradePair);
            }
            [_, _, ..] => {
                for (index, row) in group.into_iter().enumerate() {
                    row.outcome = CustomRowOutcome::Review(if index == 0 {
                        CustomReviewReason::DuplicateSourceId(id.clone())
                    } else {
                        CustomReviewReason::DuplicateSourceOccurrence(id.clone())
                    });
                }
            }
            [] | [_] => {}
        }
    }
}

fn assemble(rows: &mut [&mut CustomRow]) -> bool {
    let [first, second] = rows else { return false };
    let (sold, bought) = match (&first.outcome, &second.outcome) {
        (CustomRowOutcome::TradeLeg(a), CustomRowOutcome::TradeLeg(b))
            if a.role == CustomAmountRole::GrossSold && b.role == CustomAmountRole::GrossBought =>
        {
            (first, second)
        }
        (CustomRowOutcome::TradeLeg(a), CustomRowOutcome::TradeLeg(b))
            if b.role == CustomAmountRole::GrossSold && a.role == CustomAmountRole::GrossBought =>
        {
            (second, first)
        }
        _ => return false,
    };
    let (CustomRowOutcome::TradeLeg(debit), CustomRowOutcome::TradeLeg(credit)) =
        (&sold.outcome, &bought.outcome)
    else {
        return false;
    };
    if debit.timestamp != credit.timestamp
        || std::mem::discriminant(&debit.quantity) == std::mem::discriminant(&credit.quantity)
    {
        return false;
    }
    let fee = match (zero(debit.fee), zero(credit.fee)) {
        (true, _) => credit.fee,
        (false, true) => debit.fee,
        (false, false) => return false,
    };
    sold.outcome = CustomRowOutcome::Supported(CustomEvent::ManagedTrade(CustomTrade {
        timestamp: debit.timestamp,
        gross_sold: debit.quantity,
        gross_bought: credit.quantity,
        fee,
    }));
    bought.outcome = CustomRowOutcome::IncludedInTrade;
    true
}

const fn zero(value: CustomMoney) -> bool {
    matches!(
        value,
        CustomMoney::BtcMsat(0) | CustomMoney::QuoteMinor(0) | CustomMoney::UsdCents(0)
    )
}
