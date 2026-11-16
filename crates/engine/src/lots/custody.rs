#![doc = "The lot custody identity of one connection's account, and the connection a custody belongs to."]

use std::collections::BTreeMap;

use clams_ledger::{AccountId, Amount, ConnectionId};
use clams_lots::CustodyBalance;

use super::LotsError;

#[doc = r" The custody identity lots track for `account` of `connection`."]
pub(super) fn custody_text(connection: ConnectionId, account: AccountId) -> String {
    format!("{connection}:{account}")
}

#[doc = r" Remaining custody summed per connection, in connection order."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`LotsError::Custody`] for a custody identity that does not start with a connection, and exact"]
#[doc = r" arithmetic failures."]
pub(super) fn by_connection(
    custody: &[CustodyBalance],
) -> Result<Vec<ConnectionCustody>, LotsError> {
    let mut totals: BTreeMap<ConnectionId, Amount> = BTreeMap::new();
    for position in custody {
        let text = position.custody_id.as_str();
        let connection = text
            .split_once(':')
            .map_or(text, |(connection, _)| connection)
            .parse::<ConnectionId>()
            .map_err(|source| LotsError::Custody {
                custody: text.to_owned(),
                source,
            })?;
        let total = match totals.get(&connection) {
            Some(total) => total.checked_add(position.quantity)?,
            None => position.quantity,
        };
        totals.insert(connection, total);
    }
    Ok(totals
        .into_iter()
        .map(|(connection_id, quantity)| ConnectionCustody {
            connection_id,
            quantity,
        })
        .collect())
}

#[doc = r" Bitcoin a connection holds in custody at the holdings cutoff, in transit excluded."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectionCustody {
    #[doc = r" The connection whose accounts hold the custody."]
    pub connection_id: ConnectionId,
    #[doc = r" Exact quantity across the connection's accounts."]
    pub quantity: Amount,
}
