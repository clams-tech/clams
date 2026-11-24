#![doc = r" Bounded, declaratively mapped Custom CSV evidence."]

mod decode;
mod facts;
mod paired;
pub use facts::*;
pub use paired::TradeLeg;
mod errors;
mod mapping;
mod row;
mod types;
mod validate;
mod value;

pub use decode::decode_custom_statement;
pub use errors::{CustomDecodeError, CustomMappingError};
pub(crate) use mapping::check_mapping_size;
pub use mapping::decode_custom_mapping;
pub use types::*;
