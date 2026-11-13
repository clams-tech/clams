#![doc = "Checked sums for Bitcoin fact amounts."]
use super::FactsError;

pub(super) fn checked_sum(
    values: impl IntoIterator<Item = u64>,
    calculation: &'static str,
) -> Result<u64, FactsError> {
    values
        .into_iter()
        .try_fold(0_u64, |total, value| checked_add(total, value, calculation))
}
pub(super) fn checked_add(
    left: u64,
    right: u64,
    calculation: &'static str,
) -> Result<u64, FactsError> {
    left.checked_add(right)
        .ok_or_else(|| FactsError::AmountOverflow {
            calculation: calculation.to_owned(),
        })
}
