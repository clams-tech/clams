#![doc = "Parent-first ordering of transactions sharing one block or reported instant."]

use std::{cmp::Reverse, collections::BinaryHeap};

#[doc = "Orders transaction positions after all their supplied parents. Among ready positions the earlier input position wins. Invalid parent positions or cycles have no order."]
#[must_use]
pub fn parent_first(parents: &[Vec<usize>]) -> Option<Vec<usize>> {
    let mut waiting = Vec::with_capacity(parents.len());
    let mut children = vec![Vec::new(); parents.len()];
    let mut ready = BinaryHeap::new();
    for (child, inputs) in parents.iter().enumerate() {
        waiting.push(inputs.len());
        if inputs.is_empty() {
            ready.push(Reverse(child));
        }
        for parent in inputs {
            children.get_mut(*parent)?.push(child);
        }
    }
    let mut ordered = Vec::with_capacity(parents.len());
    while let Some(Reverse(parent)) = ready.pop() {
        ordered.push(parent);
        for child in children.get(parent)? {
            let count = waiting.get_mut(*child)?;
            *count = count.checked_sub(1)?;
            if *count == 0 {
                ready.push(Reverse(*child));
            }
        }
    }
    (ordered.len() == parents.len()).then_some(ordered)
}
