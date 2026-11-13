#![doc = "Two-sided party pairing helpers for channel facts."]
use super::PartySide;

pub(crate) struct PartyPair<'a, T> {
    side_a: &'a T,
    side_b: &'a T,
}

impl<T> Copy for PartyPair<'_, T> {}

impl<T> Clone for PartyPair<'_, T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> PartyPair<'_, T> {
    pub(crate) fn get(&self, side: PartySide) -> &T {
        match side {
            PartySide::A => self.side_a,
            PartySide::B => self.side_b,
        }
    }
}

pub(crate) fn validate_two_sides<T>(
    parties: &[T],
    side: impl Fn(&T) -> PartySide,
) -> Option<PartyPair<'_, T>> {
    let [first, second] = parties else {
        return None;
    };
    match (side(first), side(second)) {
        (PartySide::A, PartySide::B) => Some(PartyPair {
            side_a: first,
            side_b: second,
        }),
        (PartySide::B, PartySide::A) => Some(PartyPair {
            side_a: second,
            side_b: first,
        }),
        (PartySide::A, PartySide::A) | (PartySide::B, PartySide::B) => None,
    }
}
