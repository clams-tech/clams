#![doc = "The journal identity texts a stored journal derives from its journal id instead of storing them."]

const ONCHAIN_KIND: &str = "onchain-transaction";
const LIQUID_KIND: &str = "liquid-transaction";
const BITCOIN_ID_PREFIX: &str = "bitcoin:";
const TXID_TEXT_BYTES: usize = 64;

#[doc = "The canonical entity the schema derives for a journal of `canonical_kind` with `journal_id`: an on-chain"]
#[doc = "journal `bitcoin:{network}:{txid}` belongs to `ce:v1:{network}:onchain-transaction:{txid}`, and a Liquid"]
#[doc = "journal is its own entity. `None` when the journal id has neither shape."]
pub(crate) fn entity_of(canonical_kind: &str, journal_id: &str) -> Option<String> {
    match canonical_kind {
        ONCHAIN_KIND => {
            let (network, txid) = journal_id
                .strip_prefix(BITCOIN_ID_PREFIX)?
                .rsplit_once(':')?;
            (txid.len() == TXID_TEXT_BYTES && journal_id.is_ascii())
                .then(|| format!("ce:v1:{network}:{ONCHAIN_KIND}:{txid}"))
        }
        LIQUID_KIND => Some(journal_id.to_owned()),
        _ => None,
    }
}

#[doc = "The unit key the schema derives for a journal id: its last 64 characters, the displayed txid of a"]
#[doc = "transaction journal. `None` for a journal id too short or not ASCII."]
pub(crate) fn unit_key_of(journal_id: &str) -> Option<&[u8]> {
    let start = journal_id.len().checked_sub(TXID_TEXT_BYTES)?;
    journal_id
        .is_ascii()
        .then(|| journal_id.as_bytes().get(start..))
        .flatten()
}
