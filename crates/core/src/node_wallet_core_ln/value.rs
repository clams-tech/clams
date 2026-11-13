#![doc = "Conversion of millisatoshi to whole satoshis."]
#[doc = r" A movement's whole-satoshi value, or none when it is below one satoshi."]
pub(super) const fn whole_sats(msat: u64) -> Option<u64> {
    if msat >= 1000 {
        Some(msat / 1000)
    } else {
        None
    }
}
