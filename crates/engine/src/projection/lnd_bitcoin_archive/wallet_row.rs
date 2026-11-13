#![doc = "The typed view of one archived LND wallet transaction that node-wallet processing reads."]

use bitcoin::{BlockHash, Transaction, consensus, hashes::Hash as _};
use clams_source::{
    OriginalPayload,
    transactions::{NativeTransactionObservation, NativeTransactionRecord},
};

const UNKNOWN: u8 = 2;

#[doc = "The archived facts of a transaction before its consensus bytes are decoded."]
pub(crate) struct ArchivedFacts<'a> {
    #[doc = "Archived consensus bytes."]
    pub(crate) raw: &'a [u8],
    #[doc = "Confirmation height."]
    pub(crate) height: u32,
    #[doc = "Block hash and time in Unix seconds, when the source supplied them."]
    pub(crate) block: Option<([u8; 32], i64)>,
    #[doc = "Output ownership answers by output index."]
    pub(crate) outputs: &'a [(u32, bool)],
    #[doc = "Input ownership answers by input index."]
    pub(crate) inputs: &'a [(u32, bool)],
}

fn answers(count: usize, known: &[(u32, bool)]) -> Vec<u8> {
    (0..count)
        .map(|index| {
            known
                .iter()
                .find(|(position, _)| usize::try_from(*position) == Ok(index))
                .map_or(UNKNOWN, |(_, owned)| u8::from(*owned))
        })
        .collect()
}

fn put_len(out: &mut Vec<u8>, length: usize) -> Result<(), std::io::Error> {
    let length = u32::try_from(length).map_err(std::io::Error::other)?;
    out.extend_from_slice(&length.to_be_bytes());
    Ok(())
}

impl ArchivedFacts<'_> {
    #[doc = "Packs the facts into the support payload of the archive index."]
    pub(crate) fn encode(&self) -> Result<Vec<u8>, std::io::Error> {
        let transaction: Transaction =
            consensus::deserialize(self.raw).map_err(std::io::Error::other)?;
        let mut out = Vec::new();
        put_len(&mut out, self.raw.len())?;
        out.extend_from_slice(self.raw);
        out.extend_from_slice(&self.height.to_be_bytes());
        match self.block {
            Some((hash, time)) => {
                out.push(1);
                out.extend_from_slice(&hash);
                out.extend_from_slice(&time.to_be_bytes());
            }
            None => out.push(0),
        }
        for (count, known) in [
            (transaction.output.len(), self.outputs),
            (transaction.input.len(), self.inputs),
        ] {
            put_len(&mut out, count)?;
            out.extend(answers(count, known));
        }
        Ok(out)
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], String> {
        let (head, rest) = self
            .0
            .split_at_checked(count)
            .ok_or("archived LND row is truncated")?;
        self.0 = rest;
        Ok(head)
    }

    fn word(&mut self) -> Result<u32, String> {
        let bytes = self.take(4)?;
        <[u8; 4]>::try_from(bytes)
            .map(u32::from_be_bytes)
            .map_err(|error| error.to_string())
    }

    fn time(&mut self) -> Result<i64, String> {
        let bytes = self.take(8)?;
        <[u8; 8]>::try_from(bytes)
            .map(i64::from_be_bytes)
            .map_err(|error| error.to_string())
    }

    fn hash(&mut self) -> Result<[u8; 32], String> {
        let bytes = self.take(32)?;
        <[u8; 32]>::try_from(bytes).map_err(|error| error.to_string())
    }

    fn length(&mut self) -> Result<usize, String> {
        usize::try_from(self.word()?).map_err(|error| error.to_string())
    }

    fn flags(&mut self) -> Result<Vec<Option<bool>>, String> {
        let count = self.length()?;
        Ok(self
            .take(count)?
            .iter()
            .map(|flag| (*flag != UNKNOWN).then_some(*flag == 1))
            .collect())
    }
}

#[doc = "Rebuilds the transaction record a support payload written by `ArchivedFacts::encode` holds."]
pub(crate) fn archived_record(
    payload: &OriginalPayload,
) -> Result<NativeTransactionRecord, String> {
    let mut reader = Reader(&payload.bytes);
    let length = reader.length()?;
    let bytes = reader.take(length)?.to_vec();
    let height = reader.word()?;
    let (block_hash, timestamp_seconds) = if reader.take(1)? == [1] {
        let hash = BlockHash::from_byte_array(reader.hash()?);
        (Some(hash), Some(reader.time()?))
    } else {
        (None, None)
    };
    let outputs = reader.flags()?;
    let inputs = reader.flags()?;
    let transaction: Transaction =
        consensus::deserialize(&bytes).map_err(|error| error.to_string())?;
    let observed = NativeTransactionObservation {
        block_height: Some(i64::from(height)),
        block_hash,
        confirmations: Some(1),
        timestamp_seconds,
        transaction_index: None,
    };
    let known = (outputs.as_slice(), inputs.as_slice());
    Ok(NativeTransactionRecord::from_archive(
        (transaction, bytes),
        observed,
        known,
    ))
}

