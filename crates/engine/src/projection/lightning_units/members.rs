#![doc = r" The connections whose archive records are planned, and the network and asset partitions they settle in."]

use crate::connection_policy::accounts;
use crate::nwc_receipt_policy::NwcReceiptPolicyEntry;
use crate::projection::process::ProcessArchivedPlan;
use crate::projection::settlements::root::RootLightningOptions;
use crate::projection::{ArchivedLightningOptions, ProjectionError};
use clams_chart::ChartOfAccounts;
use clams_journal::instruments::ChannelDirectory;
use clams_journal::lightning::Network;
use clams_ledger::{AssetId, ConnectionId};
use clams_storage_sqlite::api::connection_policy::UnknownCounterpartyAccounts;
use std::collections::{BTreeMap, BTreeSet};

#[doc = r" The archive a connection's records come from."]
pub(in crate::projection) enum Family {
    Archive(Box<ProcessArchivedPlan>),
    Nwc(Vec<NwcReceiptPolicyEntry>),
    Phoenixd,
}

pub(in crate::projection) struct Member {
    pub(in crate::projection) connection_id: ConnectionId,
    pub(in crate::projection) partition: String,
    pub(in crate::projection) family: Family,
}

struct Partition {
    network: Network,
    asset: AssetId,
    wallets: BTreeSet<ConnectionId>,
}

#[doc = r" Every planned connection, with the partitions that bound which of them settle together."]
pub(in crate::projection) struct Members {
    chart: ChartOfAccounts,
    accounts: BTreeMap<ConnectionId, UnknownCounterpartyAccounts>,
    list: Vec<Member>,
    partitions: BTreeMap<String, Partition>,
    nwc_options: BTreeMap<ConnectionId, ArchivedLightningOptions>,
    channels: BTreeMap<ConnectionId, ChannelDirectory>,
}

impl Members {
    pub(in crate::projection) const fn new(chart: ChartOfAccounts) -> Self {
        Self {
            chart,
            accounts: BTreeMap::new(),
            list: Vec::new(),
            partitions: BTreeMap::new(),
            nwc_options: BTreeMap::new(),
            channels: BTreeMap::new(),
        }
    }

    pub(in crate::projection) fn record_accounts(
        &mut self,
        connection: ConnectionId,
        accounts: UnknownCounterpartyAccounts,
    ) {
        self.accounts.insert(connection, accounts);
    }

    pub(in crate::projection) fn iter(&self) -> impl Iterator<Item = &Member> {
        self.list.iter()
    }

    pub(in crate::projection) fn of(&self, connection: ConnectionId) -> Option<&Member> {
        self.list
            .iter()
            .find(|member| member.connection_id == connection)
    }

    pub(in crate::projection) fn add_archive(
        &mut self,
        plan: ProcessArchivedPlan,
    ) -> Result<(), ProjectionError> {
        let partition =
            self.register(plan.connection_id, plan.options.network, plan.options.asset)?;
        self.channels
            .insert(plan.connection_id, plan.options.channels.clone());
        self.list.push(Member {
            connection_id: plan.connection_id,
            partition,
            family: Family::Archive(Box::new(plan)),
        });
        Ok(())
    }

    pub(in crate::projection) fn add_nwc(
        &mut self,
        connection_id: ConnectionId,
        options: ArchivedLightningOptions,
        policy: Vec<NwcReceiptPolicyEntry>,
    ) -> Result<(), ProjectionError> {
        let partition = self.register(connection_id, options.network, options.asset)?;
        self.nwc_options.insert(connection_id, options);
        self.list.push(Member {
            connection_id,
            partition,
            family: Family::Nwc(policy),
        });
        Ok(())
    }

    pub(in crate::projection) fn add_phoenixd(
        &mut self,
        connection_id: ConnectionId,
        network: Network,
        asset: AssetId,
    ) -> Result<(), ProjectionError> {
        let partition = self.register(connection_id, network, asset)?;
        self.list.push(Member {
            connection_id,
            partition,
            family: Family::Phoenixd,
        });
        Ok(())
    }

    fn register(
        &mut self,
        connection_id: ConnectionId,
        network: Network,
        asset: AssetId,
    ) -> Result<String, ProjectionError> {
        let key = clams_storage_sqlite::lightning_partition(&network.to_string(), asset);
        let entry = self
            .partitions
            .entry(key.clone())
            .or_insert_with(|| Partition {
                network,
                asset,
                wallets: BTreeSet::new(),
            });
        if entry.network != network || entry.asset != asset {
            return Err(ProjectionError::InvalidRequest(
                "native Lightning settlement partition options conflict",
            ));
        }
        if !entry.wallets.contains(&connection_id)
            && entry.wallets.len() >= clams_journal::rules::MAX_WALLETS
        {
            return Err(ProjectionError::InvalidRequest(
                "native Lightning partition wallet limit exceeded",
            ));
        }
        entry.wallets.insert(connection_id);
        Ok(key)
    }

    pub(in crate::projection) fn root_options(
        &self,
    ) -> Result<BTreeMap<String, RootLightningOptions>, ProjectionError> {
        self.partitions
            .iter()
            .map(|(key, partition)| {
                let wallets = partition.wallets.iter().copied().collect::<Vec<_>>();
                let user_rules = accounts::user_rules(
                    wallets
                        .iter()
                        .filter_map(|wallet| Some((*wallet, self.accounts.get(wallet)?))),
                )
                .map_err(ProjectionError::invalid_because(
                    "connection policy unknown-counterparty accounts are invalid; set the policy again",
                ))?;
                Ok((
                    key.clone(),
                    RootLightningOptions::standard_v1(
                        partition.network,
                        partition.asset,
                        &wallets,
                        (&self.chart, user_rules),
                    )?,
                ))
            })
            .collect()
    }

    #[doc = r" The key of every partition, in order."]
    pub(in crate::projection) fn partition_keys(&self) -> impl Iterator<Item = &str> {
        self.partitions.keys().map(String::as_str)
    }

    #[doc = r" Each node's channel directory, by connection."]
    pub(in crate::projection) const fn channels(
        &self,
    ) -> &BTreeMap<ConnectionId, ChannelDirectory> {
        &self.channels
    }

    pub(in crate::projection) const fn nwc_options(
        &self,
    ) -> &BTreeMap<ConnectionId, ArchivedLightningOptions> {
        &self.nwc_options
    }
}
