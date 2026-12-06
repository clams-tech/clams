#![doc = "Lots request: which assets, owned accounts and selection method to fold."]

use std::collections::{BTreeMap, BTreeSet};

use clams_ledger::{AccountId, AssetId, Decimal, Timestamp};
use clams_lots::SelectionPolicy;
use clams_rates::FiatCode;
use clams_storage_sqlite::api::catalogue::ValuationPolicy;
use clams_storage_sqlite::api::{PageLimit, journal::JournalReadLimits};

use crate::{EngineRead, JournalReadError, ProjectionError, rates::RatesError};

#[doc = r" What to fold: which Bitcoin and basis assets, which accounts are owned, and which method selects lots."]
#[derive(Clone, Debug)]
pub(super) struct LotsRequest {
    #[doc = r" Source network, or absent to select the only network present. Use unscoped for missing source authority."]
    pub network: Option<String>,
    #[doc = r" Registered native Bitcoin asset, in satoshis at precision three."]
    pub bitcoin_asset: AssetId,
    #[doc = r" Registered fiat asset the basis is expressed in, at precision two."]
    pub basis_asset: AssetId,
    #[doc = r" Positive fixed-quote rates into `basis_asset` for registered pegged assets such as stablecoins."]
    pub fixed_quotes: BTreeMap<AssetId, Decimal>,
    #[doc = r" Reporting currency; acquisitions without a settled cost are valued at its stored rate."]
    pub fiat: FiatCode,
    #[doc = r" Lot selection method for every disposal."]
    pub method: SelectionPolicy,
    #[doc = r" Accounts whose Bitcoin postings are owned; see [`clams_chart::ChartOfAccounts::owned_asset_accounts`]."]
    pub owned_accounts: BTreeSet<AccountId>,
    #[doc = r" Fold only journals at or before this instant; all journals when absent."]
    pub as_of: Option<Timestamp>,
    #[doc = r" Per-page whole-journal bounds."]
    pub read_limits: JournalReadLimits,
}

#[doc = r" Why the lots of the active journal generation could not be folded."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum LotsError {
    #[doc = "The caller interrupted the operation."]
    #[error("lot calculation was cancelled")]
    Cancelled,
    #[doc = "The requested calendar is invalid or exceeds its output allowance."]
    #[error(transparent)]
    Calendar(#[from] clams_reports::balance_history::CalendarError),
    #[doc = "A retained journal identity is invalid."]
    #[error(transparent)]
    Identity(#[from] clams_ledger::IdError),
    #[doc = "The built-in Bitcoin accounting identity is absent."]
    #[error(transparent)]
    Bitcoin(#[from] crate::connections::UnregisteredBitcoinAsset),
    #[doc = "A stored rate or requested pricing hour is invalid."]
    #[error(transparent)]
    Rates(#[from] RatesError),
    #[doc = r" The active generation is absent, stale or unreadable; reprocess journals."]
    #[error(transparent)]
    Projection(#[from] ProjectionError),
    #[doc = r" Reading the generation's journals failed."]
    #[error(transparent)]
    Read(#[from] JournalReadError),
    #[doc = r" Storage rejected or could not read durable state."]
    #[error(transparent)]
    Storage(#[from] clams_storage_sqlite::api::StorageError),
    #[doc = r" The postings did not fold; the journals are out of order or inconsistent."]
    #[error(transparent)]
    Fold(#[from] clams_lots::FoldError<ValuationError>),
    #[doc = r" A lot-domain value was rejected."]
    #[error(transparent)]
    Lots(#[from] clams_lots::LotError),
    #[doc = r" Report coverage could not be stated."]
    #[error(transparent)]
    Coverage(#[from] clams_reports::CoverageError),
    #[doc = r" Exact amount arithmetic failed."]
    #[error(transparent)]
    Amount(#[from] clams_ledger::AmountError),
    #[doc = r" Holdings validation or arithmetic failed."]
    #[error(transparent)]
    Holdings(#[from] clams_reports::holdings::HoldingsError),
    #[doc = r" The gains policy or a designation was rejected."]
    #[error(transparent)]
    Policy(#[from] clams_lots::PolicyError),
    #[doc = r" The gains ledger could not settle the history under the policy."]
    #[error(transparent)]
    Ledger(#[from] clams_lots::LedgerError),
    #[doc = r" Realized-gains calculation failed while settling policy-dependent costs."]
    #[error(transparent)]
    Gains(#[from] clams_reports::realized_gains::GainsError),
    #[doc = r" A lot custody identity does not start with the connection that holds it."]
    #[error(
        "lot custody {custody} does not name its connection; full journal reprocessing is required"
    )]
    Custody {
        #[doc = r" The custody identity that was read."]
        custody: String,
        #[doc = r" Why its connection prefix is not a connection identity."]
        #[source]
        source: clams_ledger::IdError,
    },
}

#[doc = r" Why an acquisition could not be valued."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum ValuationError {
    #[doc = r" A stored exchange rate is unusable."]
    #[error(transparent)]
    Rates(#[from] RatesError),
    #[doc = r" The rate evidence reference was rejected."]
    #[error(transparent)]
    Lots(#[from] clams_lots::LotError),
    #[doc = r" Exact rate decimal conversion failed."]
    #[error(transparent)]
    Amount(#[from] clams_ledger::AmountError),
}

impl LotsRequest {
    pub(super) fn registered(
        read: &EngineRead<'_>,
        fiat: &FiatCode,
        method: SelectionPolicy,
        network: Option<String>,
        as_of: Option<Timestamp>,
        read_limits: JournalReadLimits,
    ) -> Result<Self, LotsError> {
        let bitcoin_asset = read
            .native_bitcoin_asset()?
            .ok_or(crate::connections::UnregisteredBitcoinAsset)?;
        let (basis_asset, fixed_quotes) = if let Some(basis) = read.asset_by_code(fiat.as_str())? {
            (
                basis.definition.id,
                load_fixed_quotes(read, basis.definition.id)?,
            )
        } else {
            let pair = clams_rates::CurrencyPair::btc_to(fiat.clone());
            if read.rate_coverage(&pair)?.latest.is_some() {
                (virtual_fiat_asset_id(fiat)?, BTreeMap::new())
            } else {
                return Err(clams_storage_sqlite::api::StorageError::InvalidInput(format!(
                    "fiat asset {} is not registered with native-fiat valuation and has no synced rates; run `clams rates sync --fiat {}`",
                    fiat.as_str(),
                    fiat.as_str(),
                ))
                .into());
            }
        };
        let chart = crate::chart_edit::read_chart(read)?;
        Ok(Self {
            bitcoin_asset,
            basis_asset,
            fixed_quotes,
            fiat: fiat.clone(),
            method,
            network,
            as_of,
            owned_accounts: chart.owned_asset_accounts(),
            read_limits,
        })
    }
}

fn virtual_fiat_asset_id(fiat: &FiatCode) -> Result<AssetId, LotsError> {
    let code = fiat.as_str().as_bytes();
    let [b0, b1, b2] = [
        *code.first().unwrap_or(&0),
        *code.get(1).unwrap_or(&0),
        *code.get(2).unwrap_or(&0),
    ];
    let bytes = [
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x40, 0x00, 0x80, 0x00, 0x00, 0x00, b0, b1, b2, 0x01,
    ];
    Ok(AssetId::try_from_bytes(bytes)?)
}

fn load_fixed_quotes(
    read: &EngineRead<'_>,
    basis_asset: AssetId,
) -> Result<BTreeMap<AssetId, Decimal>, LotsError> {
    let mut quotes = BTreeMap::new();
    let mut cursor = None;
    loop {
        let page = read.assets(cursor.as_ref(), PageLimit::default())?;
        for record in page.items {
            if let ValuationPolicy::FixedQuote { asset, value } = record.definition.valuation_policy
                && asset == basis_asset
                && value > Decimal::ZERO
            {
                quotes.insert(record.definition.id, value);
            }
        }
        cursor = page.next;
        if cursor.is_none() {
            break;
        }
    }
    Ok(quotes)
}
