#![doc = r" What each connection contributed to a build beyond its archive rows."]

use std::collections::BTreeMap;

use clams_journal::artifact::SourceContext;
use clams_ledger::ConnectionId;

use crate::projection::process::{JournalSourceOutcome, JournalSourceStatus};

#[doc = r" The contexts of the connections that are an eligible owned Bitcoin wallet or node, or whose archive"]
#[doc = r" took part in the build."]
pub(super) fn contexts(
    sources: &[JournalSourceOutcome],
    eligible: &BTreeMap<String, Vec<clams_bitcoin::archive::ArchiveSourceWallet>>,
    mapped: impl Iterator<Item = (ConnectionId, String)>,
) -> Vec<SourceContext> {
    let mut contexts: BTreeMap<ConnectionId, SourceContext> = BTreeMap::new();
    for (network, wallets) in eligible {
        for wallet in wallets {
            contexts
                .entry(wallet.wallet)
                .or_insert_with(|| SourceContext {
                    connection_id: wallet.wallet,
                    network: None,
                    included: false,
                })
                .network = Some(network.clone());
        }
    }
    for outcome in sources {
        let Some(connection_id) = outcome.connection_id else {
            continue;
        };
        if matches!(
            outcome.status,
            JournalSourceStatus::Journaled | JournalSourceStatus::NeedsReview
        ) {
            contexts
                .entry(connection_id)
                .or_insert_with(|| SourceContext {
                    connection_id,
                    network: None,
                    included: false,
                })
                .included = true;
        }
    }
    for (connection_id, network) in mapped {
        contexts.insert(
            connection_id,
            SourceContext {
                connection_id,
                network: Some(network),
                included: true,
            },
        );
    }
    contexts.into_values().collect()
}
