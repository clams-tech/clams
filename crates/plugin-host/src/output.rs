#![doc = r" Validates what a plugin returns into managed-balance activities and a plugin checkpoint, or rejects all of it."]

use clams_journal::plugin::{ManagedAccount, PluginCheckpoint, PluginId, PluginRecord};
use clams_journal::transfer::managed_balance::{
    BalanceEffect, ManagedAccountKind, ManagedBalanceActivity, ManagedBalanceActivityInput,
    ManagedBalanceLeg, ManagedLegTarget,
};
use clams_ledger::{Amount, AssetId, ConnectionId, DateTime, EntrySide, Utc};

use crate::error::{PluginError, plugin_text, redacted};
use crate::wit;

#[doc = r" A catalogue asset a plugin may name by code: its identity and precision in the book."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CatalogueAsset {
    #[doc = r" The book's asset."]
    pub id: AssetId,
    #[doc = r" The asset's catalogue precision; every leg amount must be at exactly this precision."]
    pub precision: u8,
}

#[doc = r" One validated page: the checkpoint to commit and whether the plugin is done or needs a full resync."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    #[doc = r" Accounts, records with their activities, and the cursor, ready to commit in one transaction."]
    pub checkpoint: PluginCheckpoint,
    #[doc = r" The plugin has no further page for this sync."]
    pub done: bool,
    #[doc = r" The plugin's cursor is no longer usable and the connection must resync in full."]
    pub full_resync_required: bool,
}

#[doc = r" What the host needs to turn plugin output into book facts; none of it reaches the plugin."]
pub(crate) struct Validation<'a> {
    pub(crate) plugin: &'a PluginId,
    pub(crate) connection: ConnectionId,
    pub(crate) mapping_version: u32,
    pub(crate) assets: &'a dyn Fn(&str) -> Option<CatalogueAsset>,
    #[doc = r" The credential and license the call was given, redacted from every rejection."]
    pub(crate) secrets: &'a [&'a [u8]],
}

impl Validation<'_> {
    fn invalid(&self, provider: Option<&str>, reason: &str) -> PluginError {
        PluginError::InvalidOutput {
            plugin: self.plugin.clone(),
            provider: provider.map(|provider| plugin_text(provider, self.secrets)),
            reason: redacted(reason, self.secrets),
        }
    }

    pub(crate) fn page(&self, output: wit::PageOutput) -> Result<Page, PluginError> {
        let records = output
            .items
            .into_iter()
            .map(|item| self.record(item))
            .collect::<Result<Vec<_>, _>>()?;
        let accounts = output
            .accounts
            .into_iter()
            .map(|account| ManagedAccount {
                provider_key: account.provider_key,
                kind: account_kind(account.kind),
                label: account.label,
            })
            .collect();
        let checkpoint = PluginCheckpoint {
            connection_id: self.connection,
            accounts,
            records,
            cursor: output.cursor,
        };
        checkpoint
            .validate()
            .map_err(|error| self.invalid(None, &error.to_string()))?;
        Ok(Page {
            checkpoint,
            done: output.done,
            full_resync_required: output.full_resync_required,
        })
    }

    fn record(&self, item: wit::Item) -> Result<PluginRecord, PluginError> {
        let activity = self.outcome(&item.provider_id, item.outcome)?;
        Ok(PluginRecord {
            provider_id: item.provider_id,
            record: item.record,
            mapping_version: self.mapping_version,
            activity,
        })
    }

    pub(crate) fn outcome(
        &self,
        provider_id: &str,
        outcome: wit::Outcome,
    ) -> Result<Option<ManagedBalanceActivity>, PluginError> {
        match outcome {
            wit::Outcome::Activity(activity) => self
                .activity(provider_id, activity)
                .map(Some)
                .map_err(|reason| self.invalid(Some(provider_id), &reason)),
            wit::Outcome::ArchiveOnly | wit::Outcome::Delete => Ok(None),
        }
    }

    fn activity(
        &self,
        provider_id: &str,
        activity: wit::Activity,
    ) -> Result<ManagedBalanceActivity, String> {
        let asset = (self.assets)(&activity.asset).ok_or_else(|| {
            format!(
                "asset {} is not in the book's catalogue",
                plugin_text(&activity.asset, self.secrets)
            )
        })?;
        let occurred_at = DateTime::<Utc>::from_timestamp(activity.occurred_at, 0)
            .ok_or_else(|| "occurred-at is outside the supported time range".to_owned())?;
        let legs = activity
            .legs
            .into_iter()
            .map(|leg| self::leg(leg, asset.precision, self.secrets))
            .collect::<Result<Vec<_>, _>>()?;
        let input = ManagedBalanceActivityInput {
            connection: self.connection,
            source_event_id: provider_id.to_owned(),
            occurred_at,
            asset: asset.id,
            description: activity.description,
            legs,
        };
        ManagedBalanceActivity::try_new(input, asset.precision).map_err(|error| error.to_string())
    }
}

fn leg(leg: wit::Leg, precision: u8, secrets: &[&[u8]]) -> Result<ManagedBalanceLeg, String> {
    let amount = Amount::parse(&leg.amount, precision).map_err(|error| {
        format!(
            "leg {} amount {}: {error}",
            plugin_text(&leg.id, secrets),
            plugin_text(&leg.amount, secrets)
        )
    })?;
    Ok(ManagedBalanceLeg {
        id: leg.id,
        target: target(leg.target),
        effect: match leg.effect {
            wit::Effect::Increase => BalanceEffect::Increase,
            wit::Effect::Decrease => BalanceEffect::Decrease,
        },
        amount,
        instrument_ref: leg.instrument_ref,
    })
}

fn target(target: wit::Target) -> ManagedLegTarget {
    match target {
        wit::Target::ManagedAccount(account) => ManagedLegTarget::ManagedAccount {
            provider_key: account.provider_key,
            kind: account_kind(account.kind),
        },
        wit::Target::Income(category) => ManagedLegTarget::Income { category },
        wit::Target::Expense(category) => ManagedLegTarget::Expense { category },
        wit::Target::Fee(category) => ManagedLegTarget::Fee { category },
        wit::Target::TransferClearing(link_key) => ManagedLegTarget::TransferClearing { link_key },
        wit::Target::Unclassified(unclassified) => ManagedLegTarget::Unclassified {
            source_kind: unclassified.source_kind,
            increases_on: match unclassified.increases_on {
                wit::Side::Debit => EntrySide::Debit,
                wit::Side::Credit => EntrySide::Credit,
            },
        },
    }
}

const fn account_kind(kind: wit::AccountKind) -> ManagedAccountKind {
    match kind {
        wit::AccountKind::Deposit => ManagedAccountKind::Deposit,
        wit::AccountKind::Credit => ManagedAccountKind::Credit,
    }
}
