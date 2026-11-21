#![doc = "Field decoding of custom statement rows."]
use super::{
    CustomAmountMapping, CustomAmountRole, CustomAmountSelector, CustomCsvMapping, CustomEvent,
    CustomEventMapping, CustomMoney, CustomPattern, CustomReferencedColumn, CustomReviewReason,
    CustomRowEvidence, CustomRowOutcome, CustomSelectedAmount, CustomSelectedValue, CustomTrade,
    CustomTransfer, value,
};
use csv::StringRecord;

pub(super) struct Fields<'a> {
    pub headers: &'a StringRecord,
    pub record: &'a StringRecord,
}

impl Fields<'_> {
    pub(super) fn decode(
        &self,
        mapping: &CustomCsvMapping,
    ) -> (Option<String>, CustomRowEvidence, CustomRowOutcome) {
        let raw_source_id = self.raw(&mapping.source_id.column);
        let source = value::source_id(raw_source_id, &mapping.stream_id, &mapping.source_id);
        let (source_id, source_review) = match source {
            Ok(source_id) => (Some(source_id), None),
            Err(reason) => (None, Some(reason)),
        };
        let raw_timestamp = self.raw(&mapping.timestamp.selector.column);
        let timestamp = value::timestamp(raw_timestamp, &mapping.timestamp);
        let matches = mapping
            .patterns
            .iter()
            .filter(|pattern| self.matches(pattern))
            .collect::<Vec<_>>();
        let evidence = CustomRowEvidence {
            raw_source_id: raw_source_id.map(str::to_owned),
            raw_timestamp: raw_timestamp.map(str::to_owned),
            referenced_columns: mapping
                .referenced_columns()
                .into_iter()
                .map(|column| CustomReferencedColumn {
                    column: column.to_owned(),
                    raw_value: self.raw(column).map(str::to_owned),
                })
                .collect(),
            amounts: matches
                .first()
                .filter(|_| matches.len() == 1)
                .map_or_else(Vec::new, |pattern| self.selected_amounts(&pattern.event)),
            matched_patterns: matches.iter().map(|pattern| pattern.name.clone()).collect(),
        };
        let outcome = if self.headers.len() == self.record.len() {
            match (source_review, timestamp, matches.as_slice()) {
                (Some(reason), _, _) | (_, Err(reason), _) => CustomRowOutcome::Review(reason),
                (_, _, []) => CustomRowOutcome::Review(CustomReviewReason::UnmatchedPattern),
                (_, Ok(timestamp), [pattern]) => self.event(
                    pattern,
                    timestamp,
                    mapping.quote_asset.as_ref().map(|asset| asset.precision),
                ),
                (_, _, _) => CustomRowOutcome::Review(CustomReviewReason::AmbiguousPatterns(
                    matches.iter().map(|pattern| pattern.name.clone()).collect(),
                )),
            }
        } else {
            CustomRowOutcome::Review(CustomReviewReason::FieldCount)
        };
        (source_id, evidence, outcome)
    }

    fn raw(&self, column: &str) -> Option<&str> {
        let index = self.headers.iter().position(|value| value == column)?;
        self.record.get(index)
    }

    fn matches(&self, pattern: &CustomPattern) -> bool {
        pattern
            .all_of
            .iter()
            .all(|predicate| self.raw(&predicate.column) == Some(predicate.equals.as_str()))
    }

    fn selected_amounts(&self, event: &CustomEventMapping) -> Vec<CustomSelectedAmount> {
        match event {
            CustomEventMapping::ManagedDeposit {
                gross_principal,
                fee,
            } => vec![
                self.selected(CustomAmountRole::GrossDepositPrincipal, gross_principal),
                self.selected(CustomAmountRole::Fee, fee),
            ],
            CustomEventMapping::ManagedWithdrawal {
                principal_excluding_fee,
                fee,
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
            CustomAmountSelector::Column(selector) => {
                CustomSelectedValue::Column(self.raw(&selector.column).map(str::to_owned))
            }
            CustomAmountSelector::LiteralZero => CustomSelectedValue::LiteralZero,
        };
        CustomSelectedAmount { role, value }
    }

    fn event(
        &self,
        pattern: &CustomPattern,
        timestamp: crate::Timestamp,
        quote_precision: Option<u8>,
    ) -> CustomRowOutcome {
        let result = match &pattern.event {
            CustomEventMapping::ManagedDeposit {
                gross_principal,
                fee,
            } => self.transfer(
                timestamp,
                CustomAmountRole::GrossDepositPrincipal,
                gross_principal,
                fee,
                CustomEvent::ManagedDeposit,
            ),
            CustomEventMapping::ManagedWithdrawal {
                principal_excluding_fee,
                fee,
            } => self.transfer(
                timestamp,
                CustomAmountRole::WithdrawalPrincipalExcludingFee,
                principal_excluding_fee,
                fee,
                CustomEvent::ManagedWithdrawal,
            ),
            CustomEventMapping::ManagedTrade {
                gross_sold,
                gross_bought,
                fee,
            } => self.trade(timestamp, gross_sold, gross_bought, fee, quote_precision),
        };
        result.map_or_else(CustomRowOutcome::Review, CustomRowOutcome::Supported)
    }

    fn transfer(
        &self,
        timestamp: crate::Timestamp,
        role: CustomAmountRole,
        principal: &CustomAmountMapping,
        fee: &CustomAmountMapping,
        construct: fn(CustomTransfer) -> CustomEvent,
    ) -> Result<CustomEvent, CustomReviewReason> {
        let principal = value::amount(self.amount_raw(principal), principal, role, None)?;
        let fee = value::amount(self.amount_raw(fee), fee, CustomAmountRole::Fee, None)?;
        let (CustomMoney::BtcMsat(principal_msat), CustomMoney::BtcMsat(fee_msat)) =
            (principal, fee)
        else {
            return Err(CustomReviewReason::InvalidAmount(role));
        };
        Ok(construct(CustomTransfer {
            timestamp,
            principal_msat,
            fee_msat,
        }))
    }

    fn trade(
        &self,
        timestamp: crate::Timestamp,
        gross_sold: &CustomAmountMapping,
        gross_bought: &CustomAmountMapping,
        fee: &CustomAmountMapping,
        quote_precision: Option<u8>,
    ) -> Result<CustomEvent, CustomReviewReason> {
        Ok(CustomEvent::ManagedTrade(CustomTrade {
            timestamp,
            gross_sold: value::amount(
                self.amount_raw(gross_sold),
                gross_sold,
                CustomAmountRole::GrossSold,
                quote_precision,
            )?,
            gross_bought: value::amount(
                self.amount_raw(gross_bought),
                gross_bought,
                CustomAmountRole::GrossBought,
                quote_precision,
            )?,
            fee: value::amount(
                self.amount_raw(fee),
                fee,
                CustomAmountRole::Fee,
                quote_precision,
            )?,
        }))
    }

    fn amount_raw(&self, mapping: &CustomAmountMapping) -> Option<&str> {
        match &mapping.selector {
            CustomAmountSelector::Column(selector) => self.raw(&selector.column),
            CustomAmountSelector::LiteralZero => None,
        }
    }
}
