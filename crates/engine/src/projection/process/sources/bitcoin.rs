#![doc = r" Finish the network-wide Bitcoin contribution after catalogue traversal."]

use super::{Prepared, State};
use crate::projection::ProjectionError;

impl State<'_> {
    pub(super) fn finish(mut self) -> Result<Prepared, ProjectionError> {
        let mut bitcoin_sources = std::mem::take(&mut self.bitcoin_sources);
        bitcoin_sources.append(&mut self.lnd_bitcoin_sources);
        for source in &mut bitcoin_sources {
            if let Some(wallets) = self.eligible_bitcoin_wallets.get(&source.scope.network) {
                source.scope.sources.extend(wallets.iter().cloned());
                source.scope.sources.sort_by(|left, right| {
                    (&left.source, left.wallet).cmp(&(&right.source, right.wallet))
                });
                source.scope.sources.dedup_by(|left, right| {
                    left.source == right.source && left.wallet == right.wallet
                });
            }
        }
        let contexts = super::context::contexts(
            &self.selection.outcomes(),
            &self.eligible_bitcoin_wallets,
            self.selection.mapped_lightning_networks(),
        );
        let mut dirty = match self.scope.take() {
            Some(scope) => scope.units(self.input.engine, &contexts)?,
            None => None,
        };
        let scope_units = dirty.as_ref().map(|dirty| dirty.units.clone());
        let bitcoin = crate::projection::process_bitcoin::prepare(
            self.input.engine,
            bitcoin_sources,
            self.input.sorter,
            self.input.cancellation,
            dirty.as_mut(),
        )?;
        self.unit_issues.extend(bitcoin.unit_issues);
        Ok(Prepared {
            dirty: dirty.map(|dirty| dirty.units),
            scope_units,
            contexts,
            unit_issues: self.unit_issues,
            lightning_hash_units: self.lightning_hash_units,
        })
    }
}
