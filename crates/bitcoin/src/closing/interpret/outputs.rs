#![doc = r" Attribution of close transaction outputs to channel sides."]
use super::CloseReview;
use bitcoin::{ScriptBuf, TxOut};

#[doc = r" Attributes each close output to a side by its shutdown script, from the chain alone."]
#[doc = r""]
#[doc = r" The single output matching neither script belongs to the side whose script matched"]
#[doc = r" no output. Equal scripts cannot be attributed and any other leftover output"]
#[doc = r" belongs to nobody."]
pub(super) fn attribute_outputs(
    scripts: &[ScriptBuf; 2],
    outputs: &[TxOut],
) -> Result<[Option<usize>; 2], CloseReview> {
    let [first_script, second_script] = scripts;
    let matching = |script: &ScriptBuf| outputs.iter().position(|o| &o.script_pubkey == script);
    if first_script == second_script && matching(first_script).is_some() {
        return Err(CloseReview::AmbiguousOutputs);
    }
    let first = matching(first_script);
    let second = matching(second_script);
    let leftover = (0..outputs.len())
        .filter(|index| Some(*index) != first && Some(*index) != second)
        .collect::<Vec<_>>();
    match (first, second, leftover.as_slice()) {
        (Some(_), Some(_) | None, []) | (None, Some(_), []) => Ok([first, second]),
        (None, Some(_), [rest]) => Ok([Some(*rest), second]),
        (Some(_), None, [rest]) => Ok([first, Some(*rest)]),
        (_, _, _) => Err(CloseReview::TransactionMismatch),
    }
}
