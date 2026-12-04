#![doc = "Pure third-party custody resolution and SQLite snapshot overlay evaluation."]

use std::collections::BTreeSet;

use clams_chart::{AccountKind, AssetAccount, ChartOfAccounts, LiabilityAccount, StandardAccount};
use clams_ledger::{AccountId, JournalGroup, JournalId, LineId, Posting, PostingRole};
use rusqlite::{Connection, params};
use thiserror::Error;

use crate::api::StorageError;
use crate::api::event_metadata::{CustodialFeePayer, EventCustody};
use crate::codec::{decode_account, decode_timestamp, map_sql_error};

#[doc = "One resolved third-party custody posting override for a live journal."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CustodyLineOverlay {
    pub(crate) event: String,
    pub(crate) journal: JournalId,
    pub(crate) line: LineId,
    pub(crate) account: AccountId,
}

#[doc = "One journal whose event carries a third-party custody decision that cannot apply to its current postings."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct IncompatibleCustody {
    pub(crate) event_id: String,
    pub(crate) journal_id: String,
    pub(crate) unit_kind: i64,
    pub(crate) unit_key: Vec<u8>,
    pub(crate) reason: String,
}

#[doc = "Result of evaluating every non-excluded event-level custody decision against current journals."]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct EvaluatedCustody {
    pub(crate) overlays: Vec<CustodyLineOverlay>,
    pub(crate) incompatible: Vec<IncompatibleCustody>,
}

#[doc = "Why an event-level third-party custody classification cannot apply to a journal or chart."]
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum CustodyResolutionError {
    #[doc = "The configured asset or liability account is not a live chart account."]
    #[error("account {0} is not a live chart account")]
    AccountNotLive(AccountId),
    #[doc = "The configured asset account is outside the Third-Party Custody subtree."]
    #[error(
        "account {0} cannot be used as a third-party custody asset account (Third-Party Custody or a subaccount)"
    )]
    InvalidAssetAccount(AccountId),
    #[doc = "The configured liability account is not a non-clearing liability account."]
    #[error(
        "account {0} cannot be used as a non-clearing liability account (such as Funds Held for Others or a subaccount)"
    )]
    InvalidLiabilityAccount(AccountId),
    #[doc = "The journal's postings cannot be classified as third-party custody."]
    #[error("journal `{journal_id}` cannot be classified as third-party custody: {reason}")]
    UnsupportedJournal {
        #[doc = "Journal that failed custodial classification."]
        journal_id: JournalId,
        #[doc = "Specific reason the journal is ineligible."]
        reason: String,
    },
}

struct ResolutionState<'a> {
    chart: &'a ChartOfAccounts,
    owned_accounts: BTreeSet<AccountId>,
    liability_clearing: AccountId,
    custody: &'a EventCustody,
    fee_charge_assets: BTreeSet<String>,
}

#[doc = "Validates that an event's custodial asset and liability accounts exist in the live chart with the required roles."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Returns [`CustodyResolutionError`] when either account is absent, retired, or has an ineligible role."]
pub fn validate_custody_targets(
    chart: &ChartOfAccounts,
    custody: &EventCustody,
) -> Result<(), CustodyResolutionError> {
    let third_party = StandardAccount::Asset(AssetAccount::ThirdPartyCustody).id();
    let liability_clearing = StandardAccount::Liability(LiabilityAccount::LiabilityClearing).id();
    if chart.get(custody.asset_account).is_none() {
        return Err(CustodyResolutionError::AccountNotLive(
            custody.asset_account,
        ));
    }
    if !chart.is_descendant_or_self(custody.asset_account, third_party) {
        return Err(CustodyResolutionError::InvalidAssetAccount(
            custody.asset_account,
        ));
    }
    let Some(liability) = chart.get(custody.liability_account) else {
        return Err(CustodyResolutionError::AccountNotLive(
            custody.liability_account,
        ));
    };
    if liability.kind() != AccountKind::Liability
        || chart.is_descendant_or_self(custody.liability_account, liability_clearing)
    {
        return Err(CustodyResolutionError::InvalidLiabilityAccount(
            custody.liability_account,
        ));
    }
    Ok(())
}

#[doc = "Resolves per-line account overrides for one journal under an event-level third-party custody decision."]
#[doc = ""]
#[doc = "Supports external receipts and sends as well as internal transfers and consolidations of custodial funds."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Returns [`CustodyResolutionError`] when the chart accounts are invalid or the journal contains unsupported postings."]
pub fn resolve_custodial_lines(
    journal: &JournalGroup,
    chart: &ChartOfAccounts,
    custody: &EventCustody,
) -> Result<Vec<(LineId, AccountId)>, CustodyResolutionError> {
    validate_custody_targets(chart, custody)?;
    let state = ResolutionState {
        chart,
        owned_accounts: chart.owned_asset_accounts(),
        liability_clearing: StandardAccount::Liability(LiabilityAccount::LiabilityClearing).id(),
        custody,
        fee_charge_assets: managed_fee_charge_assets(journal),
    };
    let mut overrides = Vec::with_capacity(journal.postings().len());
    let mut has_asset = false;
    for posting in journal.postings() {
        if let Some(target) = classify_posting(journal.id(), posting, &state, &mut has_asset)? {
            overrides.push((posting.line_id().clone(), target));
        }
    }
    if !has_asset {
        return Err(CustodyResolutionError::UnsupportedJournal {
            journal_id: journal.id().clone(),
            reason: "journal has no owned asset posting to classify as third-party custody"
                .to_owned(),
        });
    }
    Ok(overrides)
}

fn managed_fee_charge_assets(journal: &JournalGroup) -> BTreeSet<String> {
    journal
        .postings()
        .iter()
        .filter(|posting| posting.role() == PostingRole::Fee)
        .filter_map(|posting| {
            let line = posting.line_id().as_str();
            line.starts_with("charge:")
                .then(|| line.strip_suffix(":fee"))
                .flatten()
                .map(|prefix| format!("{prefix}:asset"))
        })
        .collect()
}

fn classify_posting(
    journal_id: &JournalId,
    posting: &Posting,
    state: &ResolutionState<'_>,
    has_asset: &mut bool,
) -> Result<Option<AccountId>, CustodyResolutionError> {
    let Some(account) = state.chart.get(posting.account_id()) else {
        return Err(CustodyResolutionError::UnsupportedJournal {
            journal_id: journal_id.clone(),
            reason: format!(
                "line `{}` references account {} which is not live in the chart",
                posting.line_id(),
                posting.account_id()
            ),
        });
    };
    if posting.role() == PostingRole::Fee {
        return Ok(match state.custody.fee_payer {
            CustodialFeePayer::Custodial => Some(state.custody.liability_account),
            CustodialFeePayer::Owner => None,
        });
    }
    if state.owned_accounts.contains(&posting.account_id()) {
        if state.custody.fee_payer == CustodialFeePayer::Owner
            && state.fee_charge_assets.contains(posting.line_id().as_str())
        {
            return Ok(None);
        }
        *has_asset = true;
        return Ok(Some(state.custody.asset_account));
    }
    if matches!(account.kind(), AccountKind::Income | AccountKind::Expense)
        || state
            .chart
            .is_descendant_or_self(posting.account_id(), state.liability_clearing)
    {
        return Ok(Some(state.custody.liability_account));
    }
    Err(CustodyResolutionError::UnsupportedJournal {
        journal_id: journal_id.clone(),
        reason: format!(
            "line `{}` posts to `{}` ({}), which is not an owned asset or external counterleg",
            posting.line_id(),
            account.label(),
            account.kind().as_str()
        ),
    })
}

struct StoredCustodialJournal {
    journal_key: i64,
    journal_id: String,
    event_id: String,
    seconds: i64,
    nanos: u32,
    unit_kind: i64,
    unit_key: Vec<u8>,
    custody: EventCustody,
}

#[doc = "Evaluates every non-excluded event-level custody decision against the stored journals."]
pub(crate) fn evaluate_connection_custody(
    connection: &Connection,
) -> Result<EvaluatedCustody, StorageError> {
    let has_custody: bool = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM main.event_metadata WHERE custody_asset_account IS NOT NULL AND excluded = 0)",
            [],
            |row| row.get(0),
        )
        .map_err(|error| map_sql_error("checking event custody metadata", error))?;
    if !has_custody {
        return Ok(EvaluatedCustody::default());
    }
    let chart = load_live_chart(connection)?;
    let rows = load_custodial_journals(connection)?;
    let mut evaluated = EvaluatedCustody::default();
    for item in rows {
        let journal = load_journal_group(connection, &item)?;
        match resolve_custodial_lines(&journal, &chart, &item.custody) {
            Ok(lines) => {
                for (line, account) in lines {
                    evaluated.overlays.push(CustodyLineOverlay {
                        event: item.event_id.clone(),
                        journal: journal.id().clone(),
                        line,
                        account,
                    });
                }
            }
            Err(error) => evaluated.incompatible.push(IncompatibleCustody {
                event_id: item.event_id,
                journal_id: item.journal_id,
                unit_kind: item.unit_kind,
                unit_key: item.unit_key,
                reason: error.to_string(),
            }),
        }
    }
    Ok(evaluated)
}

fn load_live_chart(connection: &Connection) -> Result<ChartOfAccounts, StorageError> {
    let accounts = crate::catalogue::accounts::all_accounts(connection)?;
    ChartOfAccounts::try_new(
        accounts
            .values()
            .map(|record| record.definition.to_chart_account())
            .collect::<Result<Vec<_>, _>>()?,
    )
    .map_err(StorageError::corrupt_because(
        "invalid chart when evaluating event custody",
    ))
}

fn load_custodial_journals(
    connection: &Connection,
) -> Result<Vec<StoredCustodialJournal>, StorageError> {
    let operation = "listing journals with event-level custody";
    let mut statement = connection
        .prepare_cached(
            "SELECT j.journal_key, j.journal_id, j.canonical_entity_id, j.timestamp_seconds, j.timestamp_nanos, \
             j.unit_kind, j.unit_key, m.custody_asset_account, m.custody_liability_account, m.custody_fee_payer \
             FROM main.event_metadata m \
             JOIN journals j ON j.canonical_entity_id = m.event_id \
             WHERE m.custody_asset_account IS NOT NULL AND m.excluded = 0 \
             ORDER BY j.journal_id",
        )
        .map_err(|error| map_sql_error(operation, error))?;
    let mut rows = statement
        .query([])
        .map_err(|error| map_sql_error(operation, error))?;
    let mut items = Vec::new();
    while let Some(row) = rows
        .next()
        .map_err(|error| map_sql_error(operation, error))?
    {
        let asset_bytes: Vec<u8> = row
            .get(7)
            .map_err(|error| map_sql_error(operation, error))?;
        let liability_bytes: Vec<u8> = row
            .get(8)
            .map_err(|error| map_sql_error(operation, error))?;
        let payer_text: String = row
            .get(9)
            .map_err(|error| map_sql_error(operation, error))?;
        let fee_payer = match payer_text.as_str() {
            "custodial" => CustodialFeePayer::Custodial,
            "owner" => CustodialFeePayer::Owner,
            _ => {
                return Err(StorageError::Corruption(
                    "unknown custody fee payer in event_metadata".to_owned(),
                ));
            }
        };
        items.push(StoredCustodialJournal {
            journal_key: row
                .get(0)
                .map_err(|error| map_sql_error(operation, error))?,
            journal_id: row
                .get(1)
                .map_err(|error| map_sql_error(operation, error))?,
            event_id: row
                .get(2)
                .map_err(|error| map_sql_error(operation, error))?,
            seconds: row
                .get(3)
                .map_err(|error| map_sql_error(operation, error))?,
            nanos: row
                .get(4)
                .map_err(|error| map_sql_error(operation, error))?,
            unit_kind: row
                .get(5)
                .map_err(|error| map_sql_error(operation, error))?,
            unit_key: row
                .get(6)
                .map_err(|error| map_sql_error(operation, error))?,
            custody: EventCustody {
                asset_account: decode_account(&asset_bytes)?,
                liability_account: decode_account(&liability_bytes)?,
                fee_payer,
            },
        });
    }
    Ok(items)
}

fn load_journal_group(
    connection: &Connection,
    item: &StoredCustodialJournal,
) -> Result<JournalGroup, StorageError> {
    let operation = "reading postings of a custodial journal";
    let mut statement = connection
        .prepare_cached(
            "SELECT l.line_id, p.account_id, i.connection_id, i.kind, i.provider_key, \
             p.asset_id, p.side, p.amount_mantissa, p.precision, p.role \
             FROM postings p \
             JOIN instruments i ON i.instrument_key = p.instrument_key \
             JOIN posting_lines l ON l.line_key = p.line_key \
             WHERE p.journal_key = ?1 \
             ORDER BY l.line_id",
        )
        .map_err(|error| map_sql_error(operation, error))?;
    let mut rows = statement
        .query(params![item.journal_key])
        .map_err(|error| map_sql_error(operation, error))?;
    let mut postings = Vec::new();
    while let Some(row) = rows
        .next()
        .map_err(|error| map_sql_error(operation, error))?
    {
        postings.push(
            crate::journal::decode_posting(row, 0)
                .map_err(|error| StorageError::Corruption(error.to_string()))?,
        );
    }
    let id = JournalId::new(&item.journal_id)
        .map_err(StorageError::corrupt_because("invalid stored journal ID"))?;
    let timestamp = decode_timestamp(item.seconds, item.nanos, "custodial journal timestamp")?;
    JournalGroup::try_new(id, timestamp, postings)
        .map_err(|error| StorageError::Corruption(format!("invalid stored journal: {error}")))
}
