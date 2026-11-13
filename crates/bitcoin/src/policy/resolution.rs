#![doc = "Applies one explicit accounting choice to its existing Bitcoin policy entry."]

use super::{
    Allocation, BitcoinWalletPolicy, OwnershipAssertion, PurposeAssertion, SpendSetAssertion,
};

#[doc = "One user decision over the existing policy assertions or an explicit value allocation."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PolicyResolution {
    #[doc = "Ownership of the exact outpoint retained by an issue."]
    Ownership(OwnershipAssertion),
    #[doc = "Purpose of one input or output."]
    Purpose(PurposeAssertion),
    #[doc = "The candidate spend set for one input."]
    SpendSet(SpendSetAssertion),
    #[doc = "Whether the policy asserts complete historical channel coverage."]
    ChannelCoverage(bool),
    #[doc = "Explicit collaborative principal, fee, burn and missing external input amounts."]
    Allocation(Allocation),
}

impl BitcoinWalletPolicy {
    #[doc = "Replaces only the entry identified by the user's decision; other policy choices are retained."]
    pub fn resolve(&mut self, txid: &str, resolution: &PolicyResolution) {
        match resolution {
            PolicyResolution::Ownership(value) => {
                self.ownership.retain(|old| old.target != value.target);
                self.ownership.push(value.clone());
            }
            PolicyResolution::Purpose(value) => {
                self.purposes
                    .retain(|old| old.txid != value.txid || old.target != value.target);
                self.purposes.push(value.clone());
            }
            PolicyResolution::SpendSet(value) => {
                self.spend_sets.retain(|old| old.outpoint != value.outpoint);
                self.spend_sets.push(value.clone());
            }
            PolicyResolution::ChannelCoverage(complete) => {
                self.channel_coverage_complete = *complete;
            }
            PolicyResolution::Allocation(value) => {
                self.allocations.insert(txid.to_owned(), value.clone());
            }
        }
    }
}
