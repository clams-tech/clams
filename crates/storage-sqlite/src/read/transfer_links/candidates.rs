#![doc = "SQL reads of unmatched non-clearing counterleg candidates for transfer suggestions."]

use clams_chart::{AssetAccount, StandardAccount};
use clams_journal::decisions::{
    JournalLine, TransferEndpointFacts, TransferLinkKey, TransferSuggestionCandidate,
};
use clams_ledger::{AccountId, JournalId, LineId};
use rusqlite::{Row, params_from_iter, types::Value};

use crate::SqliteReadView;
use crate::api::StorageError;
use crate::api::transfer_links::TransferSuggestionCandidateFilter;
use crate::codec::{account_blob, asset_blob, i128_blob};

use super::{error, facts, sql};

const CANDIDATE_FACTS_OFFSET: usize = 5;
const CANDIDATE_LINE_ID_COL: usize = 6;
const HEX_ID_LEN: usize = 64;

impl SqliteReadView {
    #[doc = "Returns the live `InternalTransferClearing` account ID when present in the chart."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns SQLite read errors."]
    pub fn transfer_clearing_account(&self) -> Result<Option<AccountId>, StorageError> {
        facts::clearing_account(&self.connection)
    }

    #[doc = "Reads eligible unmatched non-clearing counterleg candidates for the active generation."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns decoding or SQLite read errors."]
    pub fn transfer_suggestion_candidates(
        &self,
        filter: &TransferSuggestionCandidateFilter,
    ) -> Result<Vec<TransferSuggestionCandidate>, StorageError> {
        let (chart, owned) = facts::load_chart_and_owned(&self.connection)?;
        let (query, values) = build_candidates_query(filter);
        let mut statement = self.connection.prepare(&query).map_err(error)?;
        let mut rows = statement.query(params_from_iter(values)).map_err(error)?;
        let mut candidates = Vec::new();
        let mut current: Option<TransferSuggestionCandidate> = None;
        while let Some(row) = rows.next().map_err(error)? {
            let Some(mut parsed) = decode_candidate_row(row, &chart, &owned)? else {
                continue;
            };
            if let Some(active) = current.as_mut() {
                if active.line == parsed.line {
                    active.facts.custodies.append(&mut parsed.facts.custodies);
                    continue;
                }
                if let Some(finished) = current.replace(parsed) {
                    push_if_eligible(finished, &mut candidates);
                }
            } else {
                current = Some(parsed);
            }
        }
        if let Some(finished) = current {
            push_if_eligible(finished, &mut candidates);
        }
        Ok(candidates)
    }
}

fn build_candidates_query(filter: &TransferSuggestionCandidateFilter) -> (String, Vec<Value>) {
    let clearing = StandardAccount::Asset(AssetAccount::InternalTransferClearing).id();
    let mut values = vec![
        Value::Blob(account_blob(clearing).to_vec()),
        Value::Blob(i128_blob(0).to_vec()),
    ];
    let mut predicates = vec![
        "p.role=0".to_owned(),
        "p.account_id<>?1".to_owned(),
        "p.amount_mantissa<>?2".to_owned(),
        "COALESCE(m.excluded,0)=0".to_owned(),
        "a.line_id IS NULL".to_owned(),
        "NOT EXISTS (SELECT 1 FROM main.transfer_links tl WHERE tl.from_journal=j.journal_id AND tl.from_line=l.line_id)".to_owned(),
        "NOT EXISTS (SELECT 1 FROM main.transfer_links tl WHERE tl.to_journal=j.journal_id AND tl.to_line=l.line_id)".to_owned(),
    ];
    if let Some(from) = filter.from {
        values.push(Value::Integer(from.timestamp()));
        let secs = values.len();
        values.push(Value::Integer(i64::from(from.timestamp_subsec_nanos())));
        let nanos = values.len();
        predicates.push(format!(
            "(j.timestamp_seconds,j.timestamp_nanos)>=(?{secs},?{nanos})"
        ));
    }
    if let Some(to) = filter.to {
        values.push(Value::Integer(to.timestamp()));
        let secs = values.len();
        values.push(Value::Integer(i64::from(to.timestamp_subsec_nanos())));
        let nanos = values.len();
        predicates.push(format!(
            "(j.timestamp_seconds,j.timestamp_nanos)<(?{secs},?{nanos})"
        ));
    }
    if !filter.asset_ids.is_empty() {
        let mut placeholders = Vec::with_capacity(filter.asset_ids.len());
        for asset_id in &filter.asset_ids {
            values.push(Value::Blob(asset_blob(*asset_id).to_vec()));
            placeholders.push(format!("?{}", values.len()));
        }
        predicates.push(format!("p.asset_id IN ({})", placeholders.join(",")));
    }
    let columns = sql::endpoint_fact_columns("l.line_id");
    let tail_joins = sql::endpoint_fact_tail_joins("l.line_id");
    let query = format!(
        "SELECT j.journal_id,j.link_key,j.payment_hash,j.unit_kind,j.unit_key,{columns} \
         FROM journals j \
         JOIN postings p ON p.journal_key=j.journal_key \
         JOIN posting_lines l ON l.line_key=p.line_key \
         JOIN instruments i ON i.instrument_key=p.instrument_key \
         JOIN main.catalogue_accounts acc ON acc.id=p.account_id AND acc.kind<>'asset' \
         {tail_joins} \
         WHERE {} \
         ORDER BY j.timestamp_seconds,j.timestamp_nanos,j.journal_id,l.line_id",
        predicates.join(" AND ")
    );
    (query, values)
}

fn decode_candidate_row(
    row: &Row<'_>,
    chart: &clams_chart::ChartOfAccounts,
    owned: &std::collections::BTreeSet<AccountId>,
) -> Result<Option<TransferSuggestionCandidate>, StorageError> {
    let Some(facts) = facts::decode_endpoint_facts(row, CANDIDATE_FACTS_OFFSET, chart, owned)?
    else {
        return Ok(None);
    };
    let journal_id = JournalId::new(&row.get::<_, String>(0).map_err(error)?)
        .map_err(StorageError::corrupt_because("invalid candidate journal"))?;
    let line_id = LineId::new(&row.get::<_, String>(CANDIDATE_LINE_ID_COL).map_err(error)?)
        .map_err(StorageError::corrupt_because("invalid candidate line"))?;
    let link_key: Option<Vec<u8>> = row.get(1).map_err(error)?;
    let payment_hash: Option<String> = row.get(2).map_err(error)?;
    let unit_kind: i64 = row.get(3).map_err(error)?;
    let unit_key: Option<Vec<u8>> = row.get(4).map_err(error)?;
    let settlement_key = resolve_settlement_key(
        link_key,
        payment_hash,
        unit_kind,
        unit_key.as_deref(),
        &facts,
    );
    Ok(Some(TransferSuggestionCandidate {
        line: JournalLine {
            journal_id,
            line_id,
        },
        facts,
        settlement_key,
    }))
}

fn resolve_settlement_key(
    link_key: Option<Vec<u8>>,
    payment_hash: Option<String>,
    unit_kind: i64,
    unit_key: Option<&[u8]>,
    facts: &TransferEndpointFacts,
) -> Option<Vec<u8>> {
    if let Some(key) = link_key
        && !key.is_empty()
    {
        return Some(key);
    }
    if let Some(hash) = payment_hash
        && !hash.is_empty()
    {
        return Some(payment_hash_key(hash, facts.network.as_deref()));
    }
    onchain_txid_key(unit_kind, unit_key, facts.network.as_deref())
}

fn payment_hash_key(hash: String, network: Option<&str>) -> Vec<u8> {
    if let Some(network) = network
        && hash.len() == HEX_ID_LEN
    {
        return TransferLinkKey::PaymentHash {
            network,
            hash: &hash,
        }
        .to_bytes();
    }
    hash.into_bytes()
}

fn onchain_txid_key(
    unit_kind: i64,
    unit_key: Option<&[u8]>,
    network: Option<&str>,
) -> Option<Vec<u8>> {
    if unit_kind != crate::UNIT_KIND_BITCOIN_TX {
        return None;
    }
    let network = network?;
    let bytes = unit_key?;
    let Ok(txid) = std::str::from_utf8(bytes) else {
        return None;
    };
    if txid.len() != HEX_ID_LEN {
        return None;
    }
    Some(TransferLinkKey::Txid { network, txid }.to_bytes())
}

fn push_if_eligible(
    mut candidate: TransferSuggestionCandidate,
    out: &mut Vec<TransferSuggestionCandidate>,
) {
    candidate.facts.custodies.sort_unstable();
    candidate.facts.custodies.dedup();
    if !candidate.facts.counterparty
        || candidate.facts.native_relation
        || candidate.facts.amount.value().is_zero()
        || candidate.facts.custodies.len() != 1
    {
        return;
    }
    out.push(candidate);
}
