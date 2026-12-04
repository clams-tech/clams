#![doc = "Materializes archived provider observations into journals and issues for projection."]

mod collect;
pub(super) use collect::{Authorities, Seen, see, see_with_authority};
