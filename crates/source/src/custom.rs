#![doc = r" Bounded, declaratively mapped Custom CSV evidence."]

mod decode;
mod errors;
mod mapping;
mod row;
mod types;
mod value;

pub use decode::decode_custom_statement;
pub use errors::{CustomDecodeError, CustomMappingError};
pub use mapping::decode_custom_mapping;
pub use types::*;
