#![doc = r" Splitting one rule match of an acquisition day over the day's disposals in consecutive cuts."]

use clams_ledger::Amount;

use crate::{Basis, LotError, LotSelection};

#[doc = r" Splits the units a rule matched from one acquisition day over consecutive disposal `shares`"]
#[doc = r" that add up to their quantity. Each share takes its pro-rata part of the known-basis and of"]
#[doc = r" the unknown-basis units. Within each kind the matched units are laid out in acquisition order"]
#[doc = r" and cut into consecutive pieces, so the rows grow with shares plus acquisitions, never with"]
#[doc = r" their product. The day's acquisitions are one acquisition, so a known piece costs the day's"]
#[doc = r" average: `floor(C * P_end / Q) - floor(C * P_start / Q)` of the known cost `C` over the known"]
#[doc = r" quantity `Q`, and the pieces of each share and of the whole add up exactly."]
pub(super) fn split(
    selections: Vec<LotSelection>,
    shares: &[Amount],
    matched: Amount,
) -> Result<Vec<Vec<LotSelection>>, LotError> {
    let (known, unknown): (Vec<_>, Vec<_>) = selections
        .into_iter()
        .partition(|selection| matches!(selection.basis, Basis::Known(_)));
    let known_quantity = total(&known)?;
    let mut known_shares = Vec::with_capacity(shares.len());
    let mut unknown_shares = Vec::with_capacity(shares.len());
    let mut cumulative = Amount::from_msats(0);
    let mut known_before = Amount::from_msats(0);
    for share in shares {
        cumulative = cumulative.checked_add(*share)?;
        let known_through = known_quantity
            .split_proportional_floor(cumulative, matched)?
            .0;
        let known_share = known_through.checked_sub(known_before)?;
        known_before = known_through;
        unknown_shares.push(share.checked_sub(known_share)?);
        known_shares.push(known_share);
    }
    let mut rows = vec![Vec::new(); shares.len()];
    cut(known, &known_shares, &mut rows)?;
    cut(unknown, &unknown_shares, &mut rows)?;
    Ok(rows)
}

fn total(line: &[LotSelection]) -> Result<Amount, LotError> {
    let mut quantity = Amount::from_msats(0);
    for selection in line {
        quantity = quantity.checked_add(selection.quantity)?;
    }
    Ok(quantity)
}

#[doc = r" Cuts one line of selections of a single basis kind into consecutive `shares`."]
fn cut(
    line: Vec<LotSelection>,
    shares: &[Amount],
    rows: &mut [Vec<LotSelection>],
) -> Result<(), LotError> {
    let quantity = total(&line)?;
    let mut cost: Option<Amount> = None;
    for selection in &line {
        if let Basis::Known(amount) = selection.basis {
            cost = Some(match cost {
                Some(sum) => sum.checked_add(amount)?,
                None => amount,
            });
        }
    }
    let cost_through = |position: Amount| -> Result<Option<Amount>, LotError> {
        cost.map(|cost| cost.split_proportional_floor(position, quantity))
            .transpose()
            .map(|split| split.map(|(through, _)| through))
            .map_err(LotError::from)
    };
    let mut pieces = line.into_iter();
    let mut current: Option<(LotSelection, Amount)> = None;
    let mut position = Amount::from_msats(0);
    for (share, out) in shares.iter().zip(rows.iter_mut()) {
        let mut wanted = *share;
        while !wanted.value().is_zero() {
            let (selection, left) = match current.take() {
                Some(open) if !open.1.value().is_zero() => open,
                _ => {
                    let next = pieces.next().ok_or(LotError::InsufficientInventory)?;
                    let left = next.quantity;
                    (next, left)
                }
            };
            let take = if wanted.value() < left.value() {
                wanted
            } else {
                left
            };
            let end = position.checked_add(take)?;
            let basis = match (
                &selection.basis,
                cost_through(position)?,
                cost_through(end)?,
            ) {
                (Basis::Known(_), Some(start), Some(through)) => {
                    Basis::Known(through.checked_sub(start)?)
                }
                (basis, _, _) => basis.clone(),
            };
            out.push(LotSelection {
                acquisition: selection.acquisition.clone(),
                quantity: take,
                basis,
            });
            position = end;
            wanted = wanted.checked_sub(take)?;
            current = Some((selection, left.checked_sub(take)?));
        }
    }
    Ok(())
}
