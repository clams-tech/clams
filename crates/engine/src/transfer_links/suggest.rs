#![doc = "Orchestrates read-only transfer pairing suggestions and enriches results with display labels."]

use std::collections::{BTreeMap, BTreeSet};

use clams_journal::decisions::{
    BITCOIN_PEG_ASSET_CODES, MAX_STATEMENT_ONCHAIN_SKEW_SECONDS, TransferLinkInactive,
    TransferSuggestPolicy, TransferSuggestion, is_bitcoin_peg_code, suggest_transfers,
};
use clams_ledger::{AssetId, ConnectionId, Timestamp};
use clams_storage_sqlite::api::transfer_links::TransferSuggestionCandidateFilter;
use clams_storage_sqlite::api::{PageLimit, StorageError};

use crate::{CancellationToken, Engine, EngineRead, JournalReadError};

#[doc = "Parameters for finding read-only transfer pairing suggestions."]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TransferSuggestRequest {
    #[doc = "Optional inclusive lower bound on departure accounting timestamp."]
    pub from: Option<Timestamp>,
    #[doc = "Optional exclusive upper bound on departure accounting timestamp."]
    pub to: Option<Timestamp>,
    #[doc = "Optional asset identity filter keeping pairs where either endpoint carries this asset."]
    pub asset_id: Option<AssetId>,
    #[doc = "Window, fee, limit and connection filters applied by the matcher."]
    pub policy: TransferSuggestPolicy,
}

#[doc = "One ranked transfer pairing suggestion enriched with connection labels and asset codes."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransferSuggestionView {
    #[doc = "Underlying pure transfer suggestion."]
    pub suggestion: TransferSuggestion,
    #[doc = "Display label for the departure custody connection."]
    pub from_connection_label: String,
    #[doc = "Display label for the arrival custody connection."]
    pub to_connection_label: String,
    #[doc = "Departure asset code."]
    pub asset_code: String,
    #[doc = "Arrival asset code."]
    pub arrival_asset_code: String,
}

#[doc = "Read-only transfer pairing suggestions enriched for presentation."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransferSuggestionsView {
    #[doc = "Ranked suggestions up to the requested policy limit."]
    pub suggestions: Vec<TransferSuggestionView>,
    #[doc = "Whether additional valid suggestions were truncated by the policy limit."]
    pub truncated: bool,
    #[doc = "Total number of eligible candidate endpoints scanned."]
    pub candidates_scanned: usize,
}

impl EngineRead<'_> {
    #[doc = "Suggests candidate manual transfer links from unmatched counterlegs without writing."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns stale/missing journals, invalid request bounds, missing clearing account or storage failures."]
    pub fn suggest_transfer_links(
        &self,
        request: &TransferSuggestRequest,
    ) -> Result<TransferSuggestionsView, JournalReadError> {
        Engine::select_active_generation_from_read(self.view(), &CancellationToken::default())?;
        let mut policy = request.policy.clone();
        if let Some(from) = request.from {
            policy.from = Some(from);
        }
        if let Some(to) = request.to {
            policy.to = Some(to);
        }
        if let Some(asset_id) = request.asset_id {
            policy.asset_filter = Some(asset_id);
        }
        policy
            .validate()
            .map_err(|err| StorageError::InvalidInput(err.to_string()))?;
        let clearing = self.view().transfer_clearing_account()?.ok_or_else(|| {
            StorageError::MissingDependency(
                TransferLinkInactive::MissingClearingAccount.to_string(),
            )
        })?;
        let (sql_from, sql_to) =
            padded_sql_bounds(policy.from, policy.to, policy.max_window_seconds);
        let asset_ids = resolve_candidate_asset_ids(self, policy.asset_filter)?;
        let filter = TransferSuggestionCandidateFilter {
            from: sql_from,
            to: sql_to,
            asset_ids,
        };
        let candidates = self.view().transfer_suggestion_candidates(&filter)?;
        let report = suggest_transfers(&candidates, clearing, &policy)
            .map_err(|err| StorageError::InvalidInput(err.to_string()))?;
        let connection_labels = load_connection_labels(self, &report.suggestions)?;
        let asset_codes = load_asset_codes(self, &report.suggestions)?;
        let suggestions = report
            .suggestions
            .into_iter()
            .map(|suggestion| {
                let from_conn = suggestion.terms.departure_custody.0;
                let to_conn = suggestion.terms.arrival_custody.0;
                let from_asset = suggestion.terms.asset;
                let to_asset = suggestion.terms.arrival_asset;
                TransferSuggestionView {
                    from_connection_label: connection_labels
                        .get(&from_conn)
                        .cloned()
                        .unwrap_or_else(|| from_conn.to_string()),
                    to_connection_label: connection_labels
                        .get(&to_conn)
                        .cloned()
                        .unwrap_or_else(|| to_conn.to_string()),
                    asset_code: asset_codes
                        .get(&from_asset)
                        .cloned()
                        .unwrap_or_else(|| from_asset.to_string()),
                    arrival_asset_code: asset_codes
                        .get(&to_asset)
                        .cloned()
                        .unwrap_or_else(|| to_asset.to_string()),
                    suggestion,
                }
            })
            .collect();
        Ok(TransferSuggestionsView {
            suggestions,
            truncated: report.truncated,
            candidates_scanned: report.candidates_scanned,
        })
    }
}

fn padded_sql_bounds(
    from: Option<Timestamp>,
    to: Option<Timestamp>,
    max_window_seconds: i64,
) -> (Option<Timestamp>, Option<Timestamp>) {
    let reverse_seconds = max_window_seconds.min(MAX_STATEMENT_ONCHAIN_SKEW_SECONDS);
    let pad_seconds = max_window_seconds.checked_add(reverse_seconds);
    let sql_from =
        from.and_then(|start| pad_seconds.and_then(|pad| start.checked_sub_seconds(pad)));
    let sql_to = to.and_then(|end| pad_seconds.and_then(|pad| end.checked_add_seconds(pad)));
    (sql_from, sql_to)
}

fn resolve_candidate_asset_ids(
    read: &EngineRead<'_>,
    target: Option<AssetId>,
) -> Result<Vec<AssetId>, StorageError> {
    let Some(target) = target else {
        return Ok(Vec::new());
    };
    let mut ids = BTreeSet::from([target]);
    let is_peg = read
        .view()
        .asset(target)?
        .is_some_and(|record| is_bitcoin_peg_code(&record.definition.code));
    if is_peg {
        for code in BITCOIN_PEG_ASSET_CODES {
            if let Some(record) = read.view().asset_by_code(code)? {
                ids.insert(record.definition.id);
            }
        }
    }
    Ok(ids.into_iter().collect())
}

fn load_connection_labels(
    read: &EngineRead<'_>,
    suggestions: &[TransferSuggestion],
) -> Result<BTreeMap<ConnectionId, String>, StorageError> {
    let mut ids = BTreeSet::new();
    for item in suggestions {
        ids.insert(item.terms.departure_custody.0);
        ids.insert(item.terms.arrival_custody.0);
    }
    let ordered: Vec<ConnectionId> = ids.into_iter().collect();
    let limit = PageLimit::default();
    let chunk_size = usize::try_from(limit.rows()).unwrap_or(100);
    let mut labels = BTreeMap::new();
    for chunk in ordered.chunks(chunk_size.max(1)) {
        let records = read.view().connection_configurations_batch(chunk, limit)?;
        for (id, record) in chunk.iter().zip(records) {
            if let Some(config) = record {
                labels.insert(*id, config.configuration.label);
            }
        }
    }
    Ok(labels)
}

fn load_asset_codes(
    read: &EngineRead<'_>,
    suggestions: &[TransferSuggestion],
) -> Result<BTreeMap<AssetId, String>, StorageError> {
    let mut ids = BTreeSet::new();
    for item in suggestions {
        ids.insert(item.terms.asset);
        ids.insert(item.terms.arrival_asset);
    }
    let ordered: Vec<AssetId> = ids.into_iter().collect();
    let limit = PageLimit::default();
    let chunk_size = usize::try_from(limit.rows()).unwrap_or(100);
    let mut codes = BTreeMap::new();
    for chunk in ordered.chunks(chunk_size.max(1)) {
        let records = read.view().assets_batch(chunk, limit)?;
        for (id, record) in chunk.iter().zip(records) {
            if let Some(asset) = record {
                codes.insert(*id, asset.definition.code);
            }
        }
    }
    Ok(codes)
}
