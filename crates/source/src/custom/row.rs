#![doc = "Field decoding of custom statement rows."]
use super::{
    CustomAmountMapping, CustomAmountRole, CustomAmountSelector, CustomCsvMapping, CustomEvent,
    CustomEventMapping, CustomMoney, CustomPattern, CustomReferencedColumn, CustomReviewReason,
    CustomRowEvidence, CustomRowOutcome, CustomSelectedAmount, CustomSelectedValue, CustomTrade,
    CustomTransfer, value,
};
use crate::csv_mapping::CsvRow;

pub(super) struct Fields<'row>(pub(super) CsvRow<'row>);

impl Fields<'_> {
    pub(super) fn decode(
        &self,
        mapping: &CustomCsvMapping,
        columns: &[&str],
    ) -> (Option<String>, CustomRowEvidence, CustomRowOutcome) {
        let source_column = &mapping.source_id.column;
        let source = value::source_id(
            self.0.field(source_column),
            &mapping.stream_id,
            &mapping.source_id,
        );
        let (source_id, source_review) = match source {
            Ok(source_id) => (Some(source_id), None),
            Err(reason) => (None, Some(reason)),
        };
        let timestamp_column = &mapping.timestamp.selector.column;
        let timestamp = value::timestamp(self.0.field(timestamp_column), &mapping.timestamp);
        let matches = mapping
            .patterns
            .iter()
            .filter(|pattern| self.matches(pattern))
            .collect::<Vec<_>>();
        let evidence = CustomRowEvidence {
            raw_source_id: self.0.raw_field(source_column).map(str::to_owned),
            raw_timestamp: self.0.raw_field(timestamp_column).map(str::to_owned),
            referenced_columns: columns
                .iter()
                .map(|column| CustomReferencedColumn {
                    column: (*column).to_owned(),
                    raw_value: self.0.raw_field(column).map(str::to_owned),
                })
                .collect(),
            amounts: matches
                .first()
                .filter(|_| matches.len() == 1)
                .map_or_else(Vec::new, |pattern| self.selected_amounts(&pattern.event)),
            matched_patterns: matches.iter().map(|pattern| pattern.name.clone()).collect(),
        };
        let outcome = if self.0.has_expected_field_count() {
            match (source_review, timestamp, matches.as_slice()) {
                (_, _, [pattern]) if pattern.event == CustomEventMapping::Ignore => {
                    CustomRowOutcome::Skipped
                }
                (Some(reason), _, _) | (_, Err(reason), _) => CustomRowOutcome::Review(reason),
                (_, _, []) => CustomRowOutcome::Review(CustomReviewReason::UnmatchedPattern),
                (_, Ok(timestamp), [pattern]) => self.event(pattern, timestamp, mapping),
                (_, _, _) => CustomRowOutcome::Review(CustomReviewReason::AmbiguousPatterns(
                    matches.iter().map(|pattern| pattern.name.clone()).collect(),
                )),
            }
        } else {
            CustomRowOutcome::Review(CustomReviewReason::FieldCount)
        };
        (source_id, evidence, outcome)
    }

    fn matches(&self, pattern: &CustomPattern) -> bool {
        pattern
            .all_of
            .iter()
            .all(|predicate| predicate.matches(self.0.field(&predicate.column)))
    }

    fn selected_amounts(&self, event: &CustomEventMapping) -> Vec<CustomSelectedAmount> {
        match event {
            CustomEventMapping::Ignore => Vec::new(),
            CustomEventMapping::ManagedMovement { amount, fee, .. } => {
                std::iter::once(self.selected(CustomAmountRole::Movement, amount))
                    .chain(
                        fee.iter()
                            .map(|fee| self.selected(CustomAmountRole::Fee, fee)),
                    )
                    .collect()
            }
            CustomEventMapping::PairedTradeLeg { amount, fee } => vec![
                self.selected(self.leg_role(amount), amount),
                self.selected(CustomAmountRole::Fee, fee),
            ],
            CustomEventMapping::ManagedDeposit {
                gross_principal,
                fee,
                ..
            } => vec![
                self.selected(CustomAmountRole::GrossDepositPrincipal, gross_principal),
                self.selected(CustomAmountRole::Fee, fee),
            ],
            CustomEventMapping::ManagedWithdrawal {
                principal_excluding_fee,
                fee,
                ..
            } => vec![
                self.selected(
                    CustomAmountRole::WithdrawalPrincipalExcludingFee,
                    principal_excluding_fee,
                ),
                self.selected(CustomAmountRole::Fee, fee),
            ],
            CustomEventMapping::ManagedTrade {
                gross_sold,
                gross_bought,
                fee,
            } => vec![
                self.selected(CustomAmountRole::GrossSold, gross_sold),
                self.selected(CustomAmountRole::GrossBought, gross_bought),
                self.selected(CustomAmountRole::Fee, fee),
            ],
        }
    }

    fn selected(
        &self,
        role: CustomAmountRole,
        mapping: &CustomAmountMapping,
    ) -> CustomSelectedAmount {
        let value = match &mapping.selector {
            CustomAmountSelector::Column(selector)
            | CustomAmountSelector::ColumnOrZero(selector) => {
                CustomSelectedValue::Column(self.0.raw_field(&selector.column).map(str::to_owned))
            }
            CustomAmountSelector::LiteralZero => CustomSelectedValue::LiteralZero,
        };
        CustomSelectedAmount { role, value }
    }

    fn event(
        &self,
        pattern: &CustomPattern,
        timestamp: crate::Timestamp,
        csv_mapping: &CustomCsvMapping,
    ) -> CustomRowOutcome {
        let result = match &pattern.event {
            CustomEventMapping::Ignore => return CustomRowOutcome::Skipped,
            CustomEventMapping::ManagedMovement {
                movement,
                amount,
                fee,
            } => self.movement(timestamp, *movement, amount, fee.as_ref(), csv_mapping),
            CustomEventMapping::PairedTradeLeg { amount, fee } => {
                let role = self.leg_role(amount);
                let quantity = value::amount(self.amount_text(amount), amount, role, csv_mapping);
                let charge = value::amount(
                    self.amount_text(fee),
                    fee,
                    CustomAmountRole::Fee,
                    csv_mapping,
                );
                return match (quantity, charge) {
                    (Ok(quantity), Ok(fee)) => CustomRowOutcome::TradeLeg(super::TradeLeg {
                        timestamp,
                        role,
                        quantity,
                        fee,
                    }),
                    (Err(reason), _) | (_, Err(reason)) => CustomRowOutcome::Review(reason),
                };
            }
            CustomEventMapping::ManagedDeposit {
                gross_principal,
                fee,
                txid,
            } => self
                .transfer(
                    timestamp,
                    CustomAmountRole::GrossDepositPrincipal,
                    gross_principal,
                    fee,
                    txid.as_ref(),
                    csv_mapping,
                )
                .map(CustomEvent::ManagedDeposit),
            CustomEventMapping::ManagedWithdrawal {
                principal_excluding_fee,
                fee,
                txid,
            } => self
                .transfer(
                    timestamp,
                    CustomAmountRole::WithdrawalPrincipalExcludingFee,
                    principal_excluding_fee,
                    fee,
                    txid.as_ref(),
                    csv_mapping,
                )
                .map(CustomEvent::ManagedWithdrawal),
            CustomEventMapping::ManagedTrade {
                gross_sold,
                gross_bought,
                fee,
            } => self.trade(timestamp, gross_sold, gross_bought, fee, csv_mapping),
        };
        result.map_or_else(CustomRowOutcome::Review, CustomRowOutcome::Supported)
    }

    fn movement(
        &self,
        timestamp: crate::Timestamp,
        kind: super::CustomMovementKind,
        amount: &CustomAmountMapping,
        fee: Option<&CustomAmountMapping>,
        csv_mapping: &CustomCsvMapping,
    ) -> Result<CustomEvent, CustomReviewReason> {
        let amount = value::amount(
            self.amount_text(amount),
            amount,
            CustomAmountRole::Movement,
            csv_mapping,
        )?;
        let fee = fee
            .map(|fee| {
                value::amount(
                    self.amount_text(fee),
                    fee,
                    CustomAmountRole::Fee,
                    csv_mapping,
                )
            })
            .transpose()?;
        Ok(CustomEvent::ManagedMovement(super::CustomMovement {
            timestamp,
            kind,
            amount,
            fee,
        }))
    }

    fn transfer(
        &self,
        timestamp: crate::Timestamp,
        role: CustomAmountRole,
        principal: &CustomAmountMapping,
        fee: &CustomAmountMapping,
        txid_selector: Option<&super::CustomColumnSelector>,
        csv_mapping: &CustomCsvMapping,
    ) -> Result<CustomTransfer, CustomReviewReason> {
        let principal = value::amount(self.amount_text(principal), principal, role, csv_mapping)?;
        let fee = value::amount(
            self.amount_text(fee),
            fee,
            CustomAmountRole::Fee,
            csv_mapping,
        )?;
        let txid = txid_selector
            .map(|selector| value::txid(self.0.field(&selector.column), selector))
            .transpose()?
            .flatten();
        let (CustomMoney::BtcMsat(principal_msat), CustomMoney::BtcMsat(fee_msat)) =
            (principal, fee)
        else {
            return Err(CustomReviewReason::InvalidAmount(role));
        };
        Ok(CustomTransfer {
            timestamp,
            principal_msat,
            fee_msat,
            txid,
        })
    }

    fn trade(
        &self,
        timestamp: crate::Timestamp,
        gross_sold: &CustomAmountMapping,
        gross_bought: &CustomAmountMapping,
        fee: &CustomAmountMapping,
        csv_mapping: &CustomCsvMapping,
    ) -> Result<CustomEvent, CustomReviewReason> {
        Ok(CustomEvent::ManagedTrade(CustomTrade {
            timestamp,
            gross_sold: value::amount(
                self.amount_text(gross_sold),
                gross_sold,
                CustomAmountRole::GrossSold,
                csv_mapping,
            )?,
            gross_bought: value::amount(
                self.amount_text(gross_bought),
                gross_bought,
                CustomAmountRole::GrossBought,
                csv_mapping,
            )?,
            fee: value::amount(
                self.amount_text(fee),
                fee,
                CustomAmountRole::Fee,
                csv_mapping,
            )?,
        }))
    }

    fn leg_role(&self, amount: &CustomAmountMapping) -> CustomAmountRole {
        if self
            .amount_text(amount)
            .is_some_and(|s| s.trim_start().starts_with('-'))
        {
            CustomAmountRole::GrossSold
        } else {
            CustomAmountRole::GrossBought
        }
    }

    fn amount_text(&self, mapping: &CustomAmountMapping) -> Option<&str> {
        match &mapping.selector {
            CustomAmountSelector::Column(selector)
            | CustomAmountSelector::ColumnOrZero(selector) => self.0.field(&selector.column),
            CustomAmountSelector::LiteralZero => None,
        }
    }
}
