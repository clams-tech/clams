#![doc = r" Validates a plugin's BTC deposit or withdrawal into a managed transfer endpoint on Bitcoin mainnet."]

use clams_journal::transfer::{
    ManagedTransferEndpoint, ManagedTransferEndpointInput, TransferDirection, TransferFee,
};
use clams_ledger::{Amount, MAX_INSTRUMENT_KEY_BYTES, Timestamp};

use super::{Outcome, Validation};
use crate::error::plugin_text;
use crate::wit;

#[doc = r" The catalogue code currently supported for managed transfers."]
const BTC: &str = "BTC";
#[doc = r" The default network plugin transfers settle on when `network` is omitted."]
const NETWORK: &str = "bitcoin";
#[doc = r" Fractional digits of a satoshi amount at millisatoshi precision."]
const MSAT_PRECISION: u8 = 3;

impl Validation<'_> {
    pub(super) fn transfer(
        &self,
        provider_id: &str,
        transfer: wit::Transfer,
    ) -> Result<Outcome, String> {
        let settled_at = Timestamp::from_timestamp_millis(transfer.settled_at_millis)
            .ok_or_else(|| "settled-at-millis is outside the supported time range".to_owned())?;
        let asset_meta = self.asset(&transfer.asset)?;
        if transfer.asset != BTC {
            return Err(format!(
                "transfer asset {} is not supported; transfers are BTC only",
                plugin_text(&transfer.asset, self.secrets)
            ));
        }
        let managed_account = self.optional_identifier(
            transfer.managed_account,
            "transfer managed-account",
            MAX_INSTRUMENT_KEY_BYTES,
        )?;
        let network = transfer.network.unwrap_or_else(|| NETWORK.to_owned());
        let principal_msat = self.msats("principal", &transfer.principal)?;
        let fees = transfer
            .fees
            .into_iter()
            .map(|fee| self.fee(fee))
            .collect::<Result<Vec<_>, _>>()?;
        if transfer.txid.is_some() && transfer.payment_hash.is_some() {
            return Err("a transfer names at most one of txid and payment-hash".to_owned());
        }
        let endpoint = ManagedTransferEndpoint::try_from(ManagedTransferEndpointInput {
            source_id: provider_id.to_owned(),
            wallet_id: self.connection.to_string(),
            asset_id: asset_meta.id.to_string(),
            revision: 1,
            network,
            settled_at: settled_at.to_rfc3339(),
            direction: super::activity::map_pair(
                &transfer.direction,
                [
                    (wit::TransferDirection::Deposit, TransferDirection::Deposit),
                    (
                        wit::TransferDirection::Withdrawal,
                        TransferDirection::Withdrawal,
                    ),
                ],
                match transfer.direction {
                    wit::TransferDirection::Deposit => TransferDirection::Deposit,
                    wit::TransferDirection::Withdrawal => TransferDirection::Withdrawal,
                },
            ),
            principal_msat,
            fees,
            txid: self.hex("txid", transfer.txid)?,
            payment_hash: self.hex("payment-hash", transfer.payment_hash)?,
        })
        .map_err(|error| error.to_string())?;
        Ok(Outcome::Transfer {
            transfer: endpoint,
            managed_account,
        })
    }

    fn fee(&self, fee: wit::Charge) -> Result<TransferFee, String> {
        let id = plugin_text(&fee.id, self.secrets);
        if fee.rebate {
            return Err(format!(
                "transfer fee {id} is a rebate; transfers carry only fees"
            ));
        }
        if fee.quantity.asset != BTC {
            return Err(format!(
                "transfer fee {id} is in {}; transfers are BTC only",
                plugin_text(&fee.quantity.asset, self.secrets)
            ));
        }
        Ok(TransferFee {
            amount_msat: self.msats(&format!("fee {id}"), &fee.quantity.amount)?,
            id: fee.id,
        })
    }

    fn msats(&self, field: &str, text: &str) -> Result<u64, String> {
        let invalid = |reason: &dyn std::fmt::Display| {
            format!(
                "transfer {field} {}: {reason}",
                plugin_text(text, self.secrets)
            )
        };
        let amount = Amount::parse(text, MSAT_PRECISION).map_err(|error| invalid(&error))?;
        let msats = u64::try_from(amount.value().mantissa()).map_err(|error| invalid(&error))?;
        if msats == 0 {
            return Err(invalid(&"must be positive"));
        }
        Ok(msats)
    }

    fn hex(&self, field: &str, value: Option<String>) -> Result<Option<String>, String> {
        let Some(value) = value else {
            return Ok(None);
        };
        if value.len() != 64
            || !value
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(format!(
                "transfer {field} {} must be 64 lowercase hex characters",
                plugin_text(&value, self.secrets)
            ));
        }
        Ok(Some(value))
    }
}
