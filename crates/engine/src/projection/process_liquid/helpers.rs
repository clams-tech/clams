#![doc = "Whole-book Liquid ownership, asset and peg choices, and accounting review issues."]

use std::collections::{BTreeMap, BTreeSet};

use clams_journal::{artifact::UnitIssue, liquid::LiquidAssetBinding, rules::AccountRules};
use clams_ledger::{AssetId, ConnectionId};
use clams_storage_sqlite::api::catalogue::{AssetReference, ConnectionSettings};
use clams_storage_sqlite::api::{ConnectionState, PageLimit};
use elements::{AssetId as NativeAsset, BlockHash, Txid, hashes::Hash as _};

use crate::{
    EngineRead, ProjectionError,
    projection::{
        issue_detail::{self, LiquidReview},
        unit_issue::unit_issue,
    },
};

#[doc = "Scripts of every active Liquid wallet on `network`, by wallet."]
#[doc = ""]
#[doc = "A wallet that has not synced may be on this network, so its scripts count as owned until its"]
#[doc = "first sync stores its genesis; its activity then waits for that sync instead of booking as income."]
pub(super) fn owned_scripts(
    read: &EngineRead<'_>,
    network: BlockHash,
) -> Result<BTreeMap<Vec<u8>, ConnectionId>, ProjectionError> {
    let mut owned = BTreeMap::new();
    let mut cursor = None;
    loop {
        let page = read
            .connection_descriptors(cursor.as_ref(), PageLimit::default())
            .map_err(ProjectionError::SourceStorage)?;
        for descriptor in page.items {
            if descriptor.connection.state != ConnectionState::Active {
                continue;
            }
            let Some(ConnectionSettings::LiquidDescriptor(settings)) = descriptor
                .configuration
                .and_then(|record| record.configuration.settings)
            else {
                continue;
            };
            let genesis = read
                .view()
                .liquid_genesis(descriptor.connection.id)
                .map_err(ProjectionError::SourceStorage)?;
            if genesis.is_some_and(|genesis| genesis != network) {
                continue;
            }
            let mut watched_any = false;
            let mut after = None;
            loop {
                let watched_page = read
                    .view()
                    .liquid_watched_scripts_page(
                        descriptor.connection.id,
                        after,
                        clams_storage_sqlite::MAX_PAGE_ROWS,
                    )
                    .map_err(ProjectionError::SourceStorage)?;
                let Some(last) = watched_page.last() else {
                    break;
                };
                watched_any = true;
                after = Some((last.member, last.index));
                for watched in watched_page {
                    if owned
                        .insert(watched.script, descriptor.connection.id)
                        .is_some()
                    {
                        return Err(invalid(
                            "Liquid wallet descriptors overlap; configure non-overlapping wallets",
                        ));
                    }
                }
            }
            if !watched_any {
                for script in settings
                    .derived_scripts()
                    .map_err(ProjectionError::SourceStorage)?
                {
                    if owned
                        .insert(script.script.into_bytes(), descriptor.connection.id)
                        .is_some()
                    {
                        return Err(invalid(
                            "Liquid wallet descriptors overlap; configure non-overlapping wallets",
                        ));
                    }
                }
            }
        }
        cursor = page.next;
        if cursor.is_none() {
            break;
        }
    }
    Ok(owned)
}

pub(super) fn rules(
    read: &EngineRead<'_>,
    wallets: &BTreeSet<ConnectionId>,
) -> Result<AccountRules, ProjectionError> {
    let chart = crate::chart_edit::read_chart(read).map_err(ProjectionError::SourceStorage)?;
    let wallets: Vec<_> = wallets.iter().copied().collect();
    let defaults = clams_core::build_standard_liquid_rules(&chart, &wallets)?;
    let mut accounts = Vec::new();
    for wallet in &wallets {
        if let Some(account) = crate::connection_policy::accounts::stored(read, *wallet)
            .map_err(ProjectionError::SourceStorage)?
        {
            accounts.push((*wallet, account));
        }
    }
    let user = crate::connection_policy::accounts::user_rules(
        accounts.iter().map(|(wallet, account)| (*wallet, account)),
    )
    .map_err(ProjectionError::invalid_because(
        "Liquid unknown-counterparty accounts are invalid",
    ))?;
    AccountRules::try_new(defaults, user, &wallets).map_err(ProjectionError::invalid_because(
        "Liquid account rules are invalid",
    ))
}

pub(super) fn bindings(
    read: &EngineRead<'_>,
    connection: ConnectionId,
    network: BlockHash,
) -> Result<Vec<LiquidAssetBinding>, ProjectionError> {
    let mut assets: BTreeMap<NativeAsset, Option<AssetId>> = BTreeMap::new();
    let mut cursor = None;
    loop {
        let page = read
            .assets(cursor.as_ref(), PageLimit::default())
            .map_err(ProjectionError::SourceStorage)?;
        for record in page.items {
            let Some(AssetReference::Token {
                network: native_network,
                identity,
            }) = &record.definition.reference
            else {
                continue;
            };
            if *native_network != network.to_string() || record.definition.precision != 3 {
                continue;
            }
            let native = identity.parse().map_err(ProjectionError::invalid_because(
                "registered Liquid asset identity is invalid",
            ))?;
            assets
                .entry(native)
                .and_modify(|asset| *asset = None)
                .or_insert(Some(record.definition.id));
        }
        cursor = page.next;
        if cursor.is_none() {
            break;
        }
    }
    if let Some(policy) = read
        .connection_policy(connection)
        .map_err(ProjectionError::SourceStorage)?
        .and_then(|stored| stored.policy.liquid)
    {
        for binding in policy.asset_bindings {
            if binding.network != network.to_string() {
                continue;
            }
            let native = binding
                .liquid_asset
                .parse()
                .map_err(ProjectionError::invalid_because(
                    "Liquid native asset mapping is invalid",
                ))?;
            let ledger = binding
                .ledger_asset
                .parse()
                .map_err(ProjectionError::invalid_because(
                    "Liquid ledger asset mapping is invalid",
                ))?;
            let record = read
                .asset(ledger)
                .map_err(ProjectionError::SourceStorage)?
                .ok_or(invalid("mapped Liquid asset is not registered"))?;
            if record.definition.reference
                != Some(AssetReference::Token {
                    network: binding.network,
                    identity: binding.liquid_asset,
                })
                || record.definition.precision != 3
            {
                return Err(invalid(
                    "Liquid asset mapping differs from its registered native reference",
                ));
            }
            assets.insert(native, Some(ledger));
        }
    }
    Ok(assets
        .into_iter()
        .filter_map(|(native, ledger)| {
            ledger.map(|ledger| LiquidAssetBinding::new(network, native, ledger))
        })
        .collect())
}

pub(super) fn review(
    network: elements::BlockHash,
    connection: ConnectionId,
    txid: Txid,
    code: i64,
    detail: &str,
) -> Result<UnitIssue, ProjectionError> {
    let bytes = issue_detail::encode(&LiquidReview {
        txid: txid.to_string(),
        detail: detail.to_owned(),
    })?;
    let mut issue = unit_issue(
        code,
        clams_storage_sqlite::UNIT_KIND_LIQUID_TRANSACTION,
        txid.to_byte_array().to_vec(),
        Some(connection),
        0,
        bytes,
    );
    issue.event_id = Some(event_id(network, txid));
    Ok(issue)
}

pub(super) const fn invalid(message: &'static str) -> ProjectionError {
    ProjectionError::InvalidRequest(message)
}

pub(super) fn event_id(network: elements::BlockHash, txid: Txid) -> String {
    format!("liquid:{network}:{txid}")
}
