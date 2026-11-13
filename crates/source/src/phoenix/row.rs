#![doc = "Field access for Phoenix statement rows."]
use super::{
    PhoenixDirection, PhoenixKind, PhoenixPayment, PhoenixReviewReason, PhoenixRowEvidence,
};
use crate::{native_json, rfc3339};
use clams_ledger::Uuid;
use csv::StringRecord;

pub(super) struct Fields<'a> {
    pub headers: &'a StringRecord,
    pub record: &'a StringRecord,
}

impl Fields<'_> {
    fn raw(&self, name: &str) -> Option<&str> {
        let index = self.headers.iter().position(|value| value == name)?;
        self.record.get(index)
    }

    fn required(&self, name: &'static str) -> Result<&str, PhoenixReviewReason> {
        self.raw(name)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| PhoenixReviewReason::MissingField(name.to_owned()))
    }

    pub(super) fn payment(&self) -> Result<PhoenixPayment, PhoenixReviewReason> {
        let text = self.required("type")?;
        let kind = PhoenixKind::parse(text)
            .ok_or_else(|| PhoenixReviewReason::UnsupportedType(text.to_owned()))?;
        let direction = kind.direction();
        let date = self.required("date")?;
        let timestamp = rfc3339::parse_utc(date)?;
        let id = canonical_uuid(self.required("id")?)?;
        let amount = native_json::parse_ascii_i64(self.required("amount_msat")?)
            .ok_or(PhoenixReviewReason::InvalidAmount)?;
        let fee_credit = native_json::parse_ascii_i64(self.required("fee_credit_msat")?)
            .ok_or(PhoenixReviewReason::InvalidFeeCredit)?;
        let mining_fee = native_json::parse_ascii_u64(self.required("mining_fee_sat")?)
            .ok_or(PhoenixReviewReason::InvalidMiningFee)?;
        let service_fee = native_json::parse_ascii_u64(self.required("service_fee_msat")?)
            .ok_or(PhoenixReviewReason::InvalidServiceFee)?;
        let payment_hash = if kind.is_lightning() {
            let hash = self
                .raw("payment_hash")
                .filter(|value| is_lower_hex_32(value))
                .ok_or(PhoenixReviewReason::InvalidPaymentHash)?;
            Some(hash.to_owned())
        } else {
            None
        };
        validate_signed_amount(kind, amount, service_fee)?;
        Ok(PhoenixPayment {
            timestamp,
            id: id.to_owned(),
            kind,
            direction,
            signed_amount_msat: amount,
            fee_credit_msat: fee_credit,
            mining_fee_sat: mining_fee,
            service_fee_msat: service_fee,
            payment_hash,
            tx_id: self
                .raw("tx_id")
                .filter(|value| !value.is_empty())
                .map(str::to_owned),
        })
    }
}

impl From<&Fields<'_>> for PhoenixRowEvidence {
    fn from(fields: &Fields<'_>) -> Self {
        Self {
            date: owned(fields.raw("date")),
            id: owned(fields.raw("id")),
            payment_type: owned(fields.raw("type")),
            amount_msat: owned(fields.raw("amount_msat")),
            amount_fiat: owned(fields.raw("amount_fiat")),
            fee_credit_msat: owned(fields.raw("fee_credit_msat")),
            mining_fee_sat: owned(fields.raw("mining_fee_sat")),
            mining_fee_fiat: owned(fields.raw("mining_fee_fiat")),
            service_fee_msat: owned(fields.raw("service_fee_msat")),
            service_fee_fiat: owned(fields.raw("service_fee_fiat")),
            payment_hash: owned(fields.raw("payment_hash")),
            tx_id: owned(fields.raw("tx_id")),
            destination: owned(fields.raw("destination")),
            description: owned(fields.raw("description")),
        }
    }
}

fn canonical_uuid(id: &str) -> Result<&str, PhoenixReviewReason> {
    let uuid = Uuid::parse_str(id)?;
    if uuid.to_string() != id {
        return Err(PhoenixReviewReason::InvalidId);
    }
    Ok(id)
}

#[doc = r" Checks the amount sign against the direction and bounds its magnitude."]
fn validate_signed_amount(
    kind: PhoenixKind,
    amount: i64,
    service_fee: u64,
) -> Result<(), PhoenixReviewReason> {
    let magnitude = amount.unsigned_abs();
    if magnitude > maximum_msat() {
        return Err(PhoenixReviewReason::InvalidAmount);
    }
    match kind.direction() {
        PhoenixDirection::Sent
            if amount >= 0 || (kind == PhoenixKind::LightningSent && service_fee >= magnitude) =>
        {
            Err(PhoenixReviewReason::InvalidAmount)
        }
        PhoenixDirection::Received if amount <= 0 => Err(PhoenixReviewReason::InvalidAmount),
        PhoenixDirection::Sent | PhoenixDirection::Received => Ok(()),
    }
}

fn owned(value: Option<&str>) -> Option<String> {
    value.map(str::to_owned)
}

fn is_lower_hex_32(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn maximum_msat() -> u64 {
    bitcoin::Amount::MAX_MONEY.to_sat().saturating_mul(1_000)
}
