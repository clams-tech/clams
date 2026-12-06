#![doc = "Reads retained transfer links and resolves their current source posting facts in SQL batches."]

mod filtered;
mod sql;

use std::collections::BTreeMap;

use clams_chart::{AssetAccount, ChartOfAccounts, StandardAccount};
use clams_journal::decisions::{
    JournalLine, TransferEndpointFacts, TransferEndpointKind, resolve_transfer_link,
};
use clams_ledger::{AccountId, JournalId, LineId};
use rusqlite::{Connection, OptionalExtension, Row, params};
use std::collections::BTreeSet;

use crate::codec::{decode_timestamp, decode_transfer_link, map_sql_error};
use crate::{
    SqliteReadView,
    api::{
        Page, PageLimit, StorageError, TransferLinkId,
        transfer_links::{ResolvedTransferLink, TransferLink, TransferLinkCursor},
    },
};

pub(crate) use sql::adjustments_cte;

fn error(error: rusqlite::Error) -> StorageError {
    map_sql_error("reading transfer links", error)
}

fn id(bytes: &[u8]) -> Result<TransferLinkId, StorageError> {
    decode_transfer_link(bytes)
}

fn decode(row: &Row<'_>) -> Result<TransferLink, StorageError> {
    Ok(TransferLink {
        id: id(&row.get::<_, Vec<u8>>(0).map_err(error)?)?,
        from: JournalLine {
            journal_id: JournalId::new(&row.get::<_, String>(1).map_err(error)?)
                .map_err(StorageError::corrupt_because("invalid departure journal"))?,
            line_id: LineId::new(&row.get::<_, String>(2).map_err(error)?)
                .map_err(StorageError::corrupt_because("invalid departure line"))?,
        },
        to: JournalLine {
            journal_id: JournalId::new(&row.get::<_, String>(3).map_err(error)?)
                .map_err(StorageError::corrupt_because("invalid arrival journal"))?,
            line_id: LineId::new(&row.get::<_, String>(4).map_err(error)?)
                .map_err(StorageError::corrupt_because("invalid arrival line"))?,
        },
        asserted_at: decode_timestamp(
            row.get(5).map_err(error)?,
            row.get(6).map_err(error)?,
            "transfer assertion",
        )?,
    })
}

const COLUMNS: &str =
    "id,from_journal,from_line,to_journal,to_line,asserted_seconds,asserted_nanos";

pub(crate) fn by_id(
    connection: &Connection,
    link: TransferLinkId,
) -> Result<Option<TransferLink>, StorageError> {
    connection
        .query_row(
            &format!("SELECT {COLUMNS} FROM main.transfer_links WHERE id=?1"),
            params![link.as_bytes().as_slice()],
            |row| Ok(decode(row)),
        )
        .optional()
        .map_err(error)?
        .transpose()
}

pub(crate) fn by_endpoint(
    connection: &Connection,
    endpoint: &JournalLine,
) -> Result<Option<TransferLink>, StorageError> {
    connection.query_row(&format!("SELECT {COLUMNS} FROM main.transfer_links WHERE (from_journal=?1 AND from_line=?2) OR (to_journal=?1 AND to_line=?2)"),
        params![endpoint.journal_id.as_str(), endpoint.line_id.as_str()], |row| Ok(decode(row)))
        .optional().map_err(error)?.transpose()
}

pub(crate) fn read(connection: &Connection) -> Result<Vec<ResolvedTransferLink>, StorageError> {
    let mut statement = connection
        .prepare(&format!(
            "SELECT {COLUMNS} FROM main.transfer_links ORDER BY id"
        ))
        .map_err(error)?;
    let links = statement
        .query_map([], |row| Ok(decode(row)))
        .map_err(error)?
        .map(|row| row.map_err(error)?)
        .collect::<Result<Vec<_>, _>>()?;
    resolve_all(connection, links, None)
}

#[doc = "Reads one keyset page of links in identity order, resolving only that page's endpoints."]
fn read_page(
    connection: &Connection,
    after: Option<TransferLinkCursor>,
    limit: PageLimit,
) -> Result<Page<ResolvedTransferLink, TransferLinkCursor>, StorageError> {
    let mut statement = connection
        .prepare(&format!(
            "SELECT {COLUMNS} FROM main.transfer_links WHERE (?1 IS NULL OR id>?1) ORDER BY id LIMIT ?2"
        ))
        .map_err(error)?;
    let rows = usize::try_from(limit.rows()).map_err(StorageError::corrupt_because(
        "transfer link page limit exceeds platform capacity",
    ))?;
    let mut links = statement
        .query_map(
            params![
                after.map(|cursor| cursor.after_id.as_bytes().to_vec()),
                i64::from(limit.rows()).saturating_add(1)
            ],
            |row| Ok(decode(row)),
        )
        .map_err(error)?
        .map(|row| row.map_err(error)?)
        .collect::<Result<Vec<_>, _>>()?;
    let more = links.len() > rows;
    links.truncate(rows);
    let next = more
        .then(|| {
            links
                .last()
                .map(|link| TransferLinkCursor { after_id: link.id })
        })
        .flatten();
    let range = links
        .first()
        .zip(links.last())
        .map(|(first, last)| (first.id, last.id));
    Ok(Page {
        items: resolve_all(connection, links, range)?,
        next,
    })
}

fn resolve_all(
    connection: &Connection,
    links: Vec<TransferLink>,
    range: Option<(TransferLinkId, TransferLinkId)>,
) -> Result<Vec<ResolvedTransferLink>, StorageError> {
    if links.is_empty() {
        return Ok(Vec::new());
    }
    let mut facts = endpoint_facts(connection, range)?;
    let clearing = clearing_account(connection)?;
    Ok(links
        .into_iter()
        .map(|link| {
            let endpoints = facts.remove(&link.id).unwrap_or_default();
            resolved(link, endpoints, clearing)
        })
        .collect())
}

type EndpointFacts = (Option<TransferEndpointFacts>, Option<TransferEndpointFacts>);

fn clearing_account(
    connection: &Connection,
) -> Result<Option<clams_ledger::AccountId>, StorageError> {
    let clearing = StandardAccount::Asset(AssetAccount::InternalTransferClearing).id();
    let exists = connection.query_row("SELECT EXISTS(SELECT 1 FROM main.catalogue_accounts WHERE id=?1 AND deleted_revision IS NULL)",
        params![crate::codec::account_blob(clearing).to_vec()], |row| row.get::<_, bool>(0)).map_err(error)?;
    Ok(exists.then_some(clearing))
}

#[doc = "Endpoint facts of the links whose identity lies in the inclusive range, or of every link."]
fn endpoint_facts(
    connection: &Connection,
    range: Option<(TransferLinkId, TransferLinkId)>,
) -> Result<BTreeMap<TransferLinkId, EndpointFacts>, StorageError> {
    let accounts = crate::catalogue::accounts::all_accounts(connection)?;
    let chart = ChartOfAccounts::try_new(
        accounts
            .values()
            .map(|record| record.definition.to_chart_account())
            .collect::<Result<Vec<_>, _>>()?,
    )
    .map_err(StorageError::corrupt_because("invalid transfer chart"))?;
    let owned = chart.owned_asset_accounts();
    let mut statement = connection
        .prepare(&format!("{} SELECT * FROM link_facts", sql::facts_cte()))
        .map_err(error)?;
    let mut rows = statement
        .query(params![
            range.map(|(first, _)| first.as_bytes().to_vec()),
            range.map(|(_, last)| last.as_bytes().to_vec())
        ])
        .map_err(error)?;
    let mut facts = BTreeMap::<TransferLinkId, EndpointFacts>::new();
    while let Some(row) = rows.next().map_err(error)? {
        let slot = facts
            .entry(id(&row.get::<_, Vec<u8>>(0).map_err(error)?)?)
            .or_default();
        let mut endpoint = endpoint(row, &chart, &owned)?;
        let current = if row.get::<_, i64>(1).map_err(error)? == 0 {
            &mut slot.0
        } else {
            &mut slot.1
        };
        if let (Some(current), Some(endpoint)) = (current.as_mut(), endpoint.as_mut()) {
            current.custodies.append(&mut endpoint.custodies);
        } else {
            *current = endpoint;
        }
    }
    for (from, to) in facts.values_mut() {
        for endpoint in [from, to].into_iter().flatten() {
            endpoint.custodies.sort_unstable();
            endpoint.custodies.dedup();
        }
    }
    Ok(facts)
}

fn resolved(
    link: TransferLink,
    (from, to): EndpointFacts,
    clearing: Option<clams_ledger::AccountId>,
) -> ResolvedTransferLink {
    let status =
        resolve_transfer_link(&link.from, &link.to, [from.as_ref(), to.as_ref()], clearing);
    ResolvedTransferLink {
        link,
        status,
        endpoints: [from, to],
    }
}

pub(crate) fn resolve(
    connection: &Connection,
    link: TransferLink,
) -> Result<ResolvedTransferLink, StorageError> {
    let endpoints = endpoint_facts(connection, Some((link.id, link.id)))?
        .remove(&link.id)
        .unwrap_or_default();
    Ok(resolved(link, endpoints, clearing_account(connection)?))
}

fn endpoint(
    row: &Row<'_>,
    chart: &ChartOfAccounts,
    owned: &BTreeSet<AccountId>,
) -> Result<Option<TransferEndpointFacts>, StorageError> {
    if row.get::<_, Option<i64>>(2).map_err(error)?.is_none() {
        return Ok(None);
    }
    let posting = crate::journal::decode_posting(row, 3)
        .map_err(|error| StorageError::Corruption(error.to_string()))?;
    let Some(account) = chart.get(posting.account_id()) else {
        return Ok(None);
    };
    let mut custodies = Vec::new();
    if let Some(bytes) = row.get::<_, Option<Vec<u8>>>(19).map_err(error)? {
        let account = crate::codec::decode_account(&bytes)?;
        if owned.contains(&account) {
            let connection =
                crate::codec::decode_connection(&row.get::<_, Vec<u8>>(20).map_err(error)?)?;
            custodies.push((connection, account));
        }
    }
    let unit: i64 = row.get(15).map_err(error)?;
    let configuration: Option<crate::api::catalogue::ConnectionConfigurationRecord> = row
        .get::<_, Option<Vec<u8>>>(22)
        .map_err(error)?
        .map(|bytes| crate::catalogue::decode(&bytes))
        .transpose()?;
    let reported = row.get::<_, Option<String>>(23).map_err(error)?;
    let network = configuration.as_ref().and_then(|record| {
        crate::journal_read::connection_network(record.configuration.settings.as_ref(), reported)
    });
    let raw_clearing = crate::codec::decode_account(&row.get::<_, Vec<u8>>(24).map_err(error)?)?
        == StandardAccount::Asset(AssetAccount::InternalTransferClearing).id();
    Ok(Some(TransferEndpointFacts {
        account_id: posting.account_id(),
        counterparty: account.kind() != clams_chart::AccountKind::Asset,
        custodies,
        at: decode_timestamp(
            row.get(16).map_err(error)?,
            row.get(17).map_err(error)?,
            "transfer journal",
        )?,
        network: network.or(row.get(18).map_err(error)?),
        side: posting.side(),
        asset: posting.asset_id(),
        asset_code: row.get(26).map_err(error)?,
        amount: posting.amount(),
        ledger_role: posting.role(),
        excluded: row.get(13).map_err(error)?,
        account_override: row
            .get::<_, bool>(14)
            .map_err(error)?
            .then_some(posting.account_id()),
        native_relation: (matches!(
            unit,
            crate::UNIT_KIND_BITCOIN_TX
                | crate::UNIT_KIND_LIQUID_TRANSACTION
                | crate::UNIT_KIND_LIGHTNING_HASH
                | crate::UNIT_KIND_LIGHTNING_RECORD
        ) && row.get::<_, bool>(21).map_err(error)?)
            || (matches!(
                unit,
                crate::UNIT_KIND_STATEMENT_EVENT
                    | crate::UNIT_KIND_BITCOIN_TX
                    | crate::UNIT_KIND_LIGHTNING_HASH
            ) && raw_clearing)
            || (unit == crate::UNIT_KIND_MANAGED_BALANCE
                && raw_clearing
                && row.get::<_, bool>(25).map_err(error)?),
        kind: match unit {
            crate::UNIT_KIND_STATEMENT_EVENT | crate::UNIT_KIND_MANAGED_BALANCE => {
                TransferEndpointKind::Statement
            }
            crate::UNIT_KIND_BITCOIN_TX | crate::UNIT_KIND_LIQUID_TRANSACTION => {
                TransferEndpointKind::Onchain
            }
            _ => TransferEndpointKind::Other,
        },
    }))
}

impl SqliteReadView {
    #[doc = "All retained correspondences resolved once for this read snapshot, including orphaned endpoints."]
    #[doc = "# Errors"]
    #[doc = "Returns invalid retained link facts or storage failures."]
    pub fn transfer_links(&self) -> Result<&[ResolvedTransferLink], StorageError> {
        if let Some(links) = self.links.get() {
            return Ok(links);
        }
        let links = read(&self.connection)?;
        Ok(self.links.get_or_init(|| links))
    }

    #[doc = "One keyset page of retained correspondences in link-identity order, resolved for this"]
    #[doc = "snapshot; `next` continues after the page's last link."]
    #[doc = "# Errors"]
    #[doc = "Returns invalid retained link facts or storage failures."]
    pub fn transfer_links_page(
        &self,
        after: Option<TransferLinkCursor>,
        limit: PageLimit,
    ) -> Result<Page<ResolvedTransferLink, TransferLinkCursor>, StorageError> {
        read_page(&self.connection, after, limit)
    }
}
