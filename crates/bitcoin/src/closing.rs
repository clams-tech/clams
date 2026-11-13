#![doc = r" Cooperative closing transaction economics from explicit retained evidence."]
#![doc = r""]
#![doc = r" Posts the chain's outputs and fee; asserted final balances only split what the chain"]
#![doc = r" omits. Does not check signatures, peer message history or chain inclusion. Callers retain"]
#![doc = r" complete historical transactions and final state; references alone are not a"]
#![doc = r" durable record. Force closes and outstanding HTLCs are outside this boundary."]
mod interpret;
mod types;
pub use interpret::interpret_cooperative_close;
pub use types::*;
