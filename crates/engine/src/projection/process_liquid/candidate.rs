#![doc = "Builds pure Liquid planning inputs from retained transaction and output facts."]

use std::collections::{BTreeMap, BTreeSet};

use clams_journal::liquid::{
    LiquidAssetBinding, LiquidConfirmation, LiquidError, LiquidOwnership, LiquidPlanOutcome,
    LiquidPlanningFacts, LiquidPlanningInput, LiquidPlanningOutput, OutputValue,
    plan_liquid_transaction,
};
use clams_journal::{JournalEnvelope, JournalOrigin, apply_account_rules, rules::AccountRules};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::{
    ISSUE_CODE_LIQUID_ACCOUNT_REVIEW, ISSUE_CODE_LIQUID_NEEDS_REVIEW,
    api::archive::LiquidHistoryRow,
};
use elements::{BlockHash, OutPoint, Transaction, TxOut, Txid, hashes::Hash as _};

use super::helpers::{invalid, review};
use crate::{EngineRead, ProjectionError, projection::liquid_reason_text};

pub(super) struct Accounting<'a> {
    pub read: &'a EngineRead<'a>,
    pub connection: ConnectionId,
    pub network: BlockHash,
    pub owned: &'a BTreeMap<Vec<u8>, ConnectionId>,
    pub wallets: &'a BTreeSet<ConnectionId>,
    pub rules: &'a AccountRules,
    pub bindings: &'a [LiquidAssetBinding],
}

pub(super) enum Outcome {
    Journal(
        Box<JournalEnvelope>,
        Option<clams_journal::artifact::UnitIssue>,
    ),
    Review(clams_journal::artifact::UnitIssue),
    NoValue,
}

impl Accounting<'_> {
    pub(super) fn prepare(&self, row: LiquidHistoryRow) -> Result<Outcome, ProjectionError> {
        let txid = Txid::from_byte_array(row.txid);
        let canonical = self
            .read
            .view()
            .liquid_transaction_connections(row.txid)
            .map_err(ProjectionError::SourceStorage)?
            .into_iter()
            .find(|connection| self.wallets.contains(connection));
        if canonical != Some(self.connection) {
            return Ok(Outcome::NoValue);
        }
        let transaction = self
            .transaction(row.txid)?
            .ok_or(invalid("Liquid transaction bytes are missing"))?;
        let header = self
            .read
            .view()
            .liquid_archive_confirmations(self.connection, &self.network.to_string(), &[row.txid])
            .map_err(ProjectionError::SourceStorage)?
            .remove(&row.txid)
            .ok_or(invalid("Liquid transaction confirmation is missing"))?;
        let time = clams_ledger::Timestamp::from_timestamp(i64::from(header.time), 0)
            .ok_or(invalid("Liquid confirmation time is out of range"))?;
        let facts = LiquidPlanningFacts {
            network: self.network,
            txid,
            confirmation: Some(LiquidConfirmation::new(
                BlockHash::from_byte_array(header.hash),
                row.height,
                time,
            )),
            inputs: transaction
                .input
                .iter()
                .enumerate()
                .map(|(vin, input)| {
                    self.input(
                        u32::try_from(vin).map_err(ProjectionError::invalid_because(
                            "Liquid input index is invalid",
                        ))?,
                        input,
                    )
                })
                .collect::<Result<_, _>>()?,
            outputs: self.outputs(txid, &transaction)?,
        };
        let plan = match plan_liquid_transaction(&facts,self.bindings,None) {
            Ok(LiquidPlanOutcome::Planned(plan)) => plan,
            Ok(LiquidPlanOutcome::NoWalletValue) => return Ok(Outcome::NoValue),
            Ok(LiquidPlanOutcome::NeedsReview(reason)) => return self.review(txid,ISSUE_CODE_LIQUID_NEEDS_REVIEW,liquid_reason_text::ordinary_text(&reason)),
            Err(LiquidError::MissingAsset(asset)) => return self.review(txid,ISSUE_CODE_LIQUID_NEEDS_REVIEW,&format!("native asset {asset} has no unique registered asset mapping; add its asset reference or set liquid.asset_bindings")),
            Err(error) => return Err(ProjectionError::invalid_because("Liquid acquired facts could not be planned")(error)),
        };
        match apply_account_rules(&plan, self.rules) {
            Ok(journalized) => {
                let origin = JournalOrigin::new(
                    super::helpers::event_id(self.network, txid),
                    "liquid-transaction",
                )
                .map_err(ProjectionError::invalid_because(
                    "Liquid journal origin is invalid",
                ))?;
                let policy = self
                    .read
                    .connection_policy(self.connection)
                    .map_err(ProjectionError::SourceStorage)?
                    .and_then(|stored| stored.policy.liquid)
                    .unwrap_or_default();
                let unbound = policy.unbound_peg(&txid.to_string(), &transaction);
                let issue = unbound.then(|| super::helpers::review(self.network, self.connection, txid, ISSUE_CODE_LIQUID_NEEDS_REVIEW, "Liquid peg endpoint is unbound; set liquid.pegs in the connection policy")).transpose()?;
                let is_send = matches!(
                    journalized.activity(),
                    clams_journal::ActivityKind::Liquid(clams_journal::LiquidActivityKind::Send)
                );
                let mut envelope = journalized.into_envelope(origin);
                if is_send && let Some(address) = self.primary_external_recipient(&transaction) {
                    envelope = envelope.with_details(clams_journal::JournalSourceDetails {
                        counterparty_address: Some(address),
                        ..clams_journal::JournalSourceDetails::default()
                    });
                }
                Ok(Outcome::Journal(Box::new(envelope), issue))
            }
            Err(error) => self.review(txid, ISSUE_CODE_LIQUID_ACCOUNT_REVIEW, &error.to_string()),
        }
    }

    fn transaction(&self, txid: [u8; 32]) -> Result<Option<Transaction>, ProjectionError> {
        self.read
            .view()
            .liquid_archive_transaction(&self.network.to_string(), txid)
            .map_err(ProjectionError::SourceStorage)?
            .map(|bytes| {
                elements::encode::deserialize(&bytes).map_err(ProjectionError::invalid_because(
                    "Liquid archived transaction is malformed",
                ))
            })
            .transpose()
    }

    fn primary_external_recipient(&self, transaction: &Transaction) -> Option<String> {
        let params = liquid_address_params(&self.network.to_string());
        for output in &transaction.output {
            if output.is_fee() || output.script_pubkey.is_op_return() {
                continue;
            }
            if !matches!(self.owner(output), LiquidOwnership::External) {
                continue;
            }
            if let Some(address) =
                elements::Address::from_script(&output.script_pubkey, None, params)
            {
                return Some(address.to_string());
            }
        }
        None
    }

    fn owner(&self, output: &TxOut) -> LiquidOwnership {
        self.script_owner(output.script_pubkey.as_bytes())
    }

    fn script_owner(&self, script: &[u8]) -> LiquidOwnership {
        self.owned
            .get(script)
            .map_or(LiquidOwnership::External, |wallet| {
                LiquidOwnership::Owned(*wallet)
            })
    }

    fn value(
        &self,
        outpoint: OutPoint,
        output: &TxOut,
    ) -> Result<Option<OutputValue>, ProjectionError> {
        if let (Some(asset), Some(atoms)) = (output.asset.explicit(), output.value.explicit()) {
            return Ok(Some(OutputValue::new(asset, atoms)));
        }
        let Some(value) = self
            .opened(outpoint)?
            .as_ref()
            .map(output_value)
            .transpose()?
        else {
            return Ok(None);
        };
        if output
            .asset
            .explicit()
            .is_some_and(|asset| asset != value.asset())
        {
            return Ok(None);
        }
        Ok(Some(OutputValue::new(
            output.asset.explicit().unwrap_or(value.asset()),
            output.value.explicit().unwrap_or(value.atoms()),
        )))
    }

    fn opened(
        &self,
        outpoint: OutPoint,
    ) -> Result<Option<clams_storage_sqlite::LiquidOpenedOutput>, ProjectionError> {
        self.read
            .view()
            .liquid_opened_output(
                &self.network.to_string(),
                bitcoin::Txid::from_byte_array(outpoint.txid.to_byte_array()),
                outpoint.vout,
            )
            .map_err(ProjectionError::SourceStorage)
    }

    fn input(
        &self,
        vin: u32,
        input: &elements::TxIn,
    ) -> Result<LiquidPlanningInput, ProjectionError> {
        let parent = if input.is_pegin {
            None
        } else {
            self.transaction(input.previous_output.txid.to_byte_array())?
        };
        let index = usize::try_from(input.previous_output.vout).map_err(
            ProjectionError::invalid_because("Liquid previous output index is invalid"),
        )?;
        let output = parent.as_ref().and_then(|parent| parent.output.get(index));
        let (ownership, value) = match output {
            Some(output) => (
                self.owner(output),
                self.value(input.previous_output, output)?,
            ),
            None if input.is_pegin => (LiquidOwnership::External, None),
            None if input.is_coinbase() => (LiquidOwnership::External, None),
            None => match self.opened(input.previous_output)? {
                Some(opened) => (
                    self.script_owner(&opened.script),
                    Some(output_value(&opened)?),
                ),
                None => (LiquidOwnership::Unknown, None),
            },
        };
        let issued = if input.has_issuance() {
            let (asset, token) = input.issuance_ids();
            [
                (asset, input.asset_issuance.amount),
                (token, input.asset_issuance.inflation_keys),
            ]
            .into_iter()
            .filter(|(_, value)| !matches!(value, elements::confidential::Value::Null))
            .map(|(asset, value)| value.explicit().map(|atoms| OutputValue::new(asset, atoms)))
            .collect()
        } else {
            Vec::new()
        };
        Ok(LiquidPlanningInput {
            vin,
            outpoint: input.previous_output,
            ownership,
            value,
            issued,
            has_issuance: !input.asset_issuance.is_null(),
            pegin: input.is_pegin,
        })
    }

    fn outputs(
        &self,
        txid: Txid,
        transaction: &Transaction,
    ) -> Result<Vec<LiquidPlanningOutput>, ProjectionError> {
        let mut outputs = Vec::new();
        for (vout, output) in transaction.output.iter().enumerate() {
            if output.value.explicit() == Some(0) && output.script_pubkey.is_provably_unspendable()
            {
                continue;
            }
            let vout = u32::try_from(vout).map_err(ProjectionError::invalid_because(
                "Liquid output index is invalid",
            ))?;
            let fee = output.is_fee();
            let pegout = output.pegout_data().is_some_and(|pegout| pegout.value > 0);
            outputs.push(LiquidPlanningOutput {
                vout,
                ownership: self.owner(output),
                value: self.value(OutPoint::new(txid, vout), output)?,
                fee,
                pegout,
                burn: !fee && !pegout && output.script_pubkey.is_provably_unspendable(),
            });
        }
        Ok(outputs)
    }

    fn review(&self, txid: Txid, code: i64, detail: &str) -> Result<Outcome, ProjectionError> {
        Ok(Outcome::Review(review(
            self.network,
            self.connection,
            txid,
            code,
            detail,
        )?))
    }
}

fn liquid_address_params(genesis_hex: &str) -> &'static elements::AddressParams {
    match genesis_hex {
        "1466275836220db2944ca059a3a10ef6fd2ea684b0688d2c379296888a206003" => {
            &elements::AddressParams::LIQUID
        }
        "a771da8e52ee6ad581ed1e9a99825e5b3b7992225534eaa2ae23244fe26ab1c1" => {
            &elements::AddressParams::LIQUID_TESTNET
        }
        _ => &elements::AddressParams::ELEMENTS,
    }
}

fn output_value(
    value: &clams_storage_sqlite::LiquidOpenedOutput,
) -> Result<OutputValue, ProjectionError> {
    let asset = elements::AssetId::from_slice(&value.asset).map_err(
        ProjectionError::invalid_because("Liquid archived asset identity is invalid"),
    )?;
    Ok(OutputValue::new(asset, value.value))
}
