#![doc = "Validation and planning of wallet movements settled without HTLCs."]
use clams_ledger::{Amount, AssetId, ConnectionId, EntrySide, JournalId};

use super::super::ManagedTransferError;
use super::super::TransferDirection;
use super::super::endpoint::{bounded_id, timestamp};
use super::input::{LightningMovementFeeInput, LightningMovementInput};
use crate::movement::{Custody, Holding, Quantity, intent};
use crate::{
    AccountRole, ActivityKind, JournalPlan, LightningActivityKind, PlanEventKind, PostingIntent,
};

impl LightningMovementInput {
    pub(super) fn canonical(&self) -> Result<Self, ManagedTransferError> {
        bounded_id(&self.id)?;
        let maximum = bitcoin::Amount::MAX_MONEY
            .to_sat()
            .saturating_mul(clams_ledger::MSATS_PER_SAT);
        let total = self
            .principal_msat
            .checked_add(self.fee_msat)
            .ok_or(ManagedTransferError::InvalidEndpoint)?;
        let well_formed = match self.direction {
            TransferDirection::Deposit => {
                self.principal_msat > 0 && self.fee_msat <= self.principal_msat
            }
            TransferDirection::Withdrawal => total > 0,
        };
        if !well_formed || total > maximum || self.network.len() > 16 {
            return Err(ManagedTransferError::InvalidEndpoint);
        }
        let network = self
            .network
            .parse::<bitcoin::Network>()
            .map_err(|error| ManagedTransferError::unparsable("network", &error))?;
        Ok(Self {
            network: network.to_string(),
            wallet_id: self.wallet_id.parse::<ConnectionId>()?.to_string(),
            settled_at: timestamp(&self.settled_at)?.to_rfc3339(),
            ..self.clone()
        })
    }

    pub(super) fn plan(&self, asset: AssetId) -> Result<JournalPlan, ManagedTransferError> {
        let wallet = self.wallet_id.parse::<ConnectionId>()?;
        let holding = |msats: u64| Holding {
            wallet,
            custody: Custody::Lightning,
            quantity: Quantity {
                asset,
                amount: Amount::from_msats(msats),
            },
        };
        let (activity_kind, event_kind, asset_side, counterparty_side, asset_msats) =
            match self.direction {
                TransferDirection::Deposit => (
                    LightningActivityKind::Receive,
                    PlanEventKind::Deposit,
                    EntrySide::Debit,
                    EntrySide::Credit,
                    self.principal_msat.checked_sub(self.fee_msat),
                ),
                TransferDirection::Withdrawal => (
                    LightningActivityKind::Send,
                    if self.principal_msat == 0 {
                        PlanEventKind::Charges
                    } else {
                        PlanEventKind::Withdrawal
                    },
                    EntrySide::Credit,
                    EntrySide::Debit,
                    self.principal_msat.checked_add(self.fee_msat),
                ),
            };
        let asset_msats = asset_msats.ok_or(ManagedTransferError::InvalidEndpoint)?;
        let activity = ActivityKind::Lightning(activity_kind);
        let fee_role = match self.fee {
            LightningMovementFeeInput::Fee => AccountRole::Fee,
            LightningMovementFeeInput::LiquidityFee => AccountRole::LiquidityFee,
            LightningMovementFeeInput::OnChainFee => AccountRole::OnChainFee,
        };
        let legs = [
            (
                "principal:asset",
                holding(asset_msats),
                asset_side,
                AccountRole::LightningAsset,
            ),
            (
                "principal:counterparty",
                holding(self.principal_msat),
                counterparty_side,
                AccountRole::Counterparty,
            ),
            ("fee", holding(self.fee_msat), EntrySide::Debit, fee_role),
        ];
        let postings = legs
            .into_iter()
            .filter(|(_, holding, _, _)| holding.quantity.amount != Amount::from_msats(0))
            .map(|(line, holding, side, role)| intent(line, holding, side, role, activity))
            .collect::<Result<Vec<PostingIntent>, _>>()
            .map_err(|error| ManagedTransferError::unparsable("movement posting", &error))?;
        let id = JournalId::new(&format!(
            "lightning:{}:movement:{}:{}",
            self.network, self.wallet_id, self.id
        ))?;
        Ok(
            JournalPlan::new(id, timestamp(&self.settled_at)?, activity, postings)
                .with_event_kind(event_kind),
        )
    }
}
