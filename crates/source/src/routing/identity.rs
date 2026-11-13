#![doc = "Core Lightning channel identity decoding."]
use super::{ChannelDecodeError as Error, ClnChannelIdentity, decode::string};
use crate::Cause;
use serde_json::{Map, Value};

pub(super) fn cln(raw: &Map<String, Value>) -> Result<Option<ClnChannelIdentity>, Error> {
    let Some(id) = string(raw, "channel_id")? else {
        return Ok(None);
    };
    let channel_id = id
        .parse()
        .map_err(|error| Error::InvalidField("channel_id", Cause::from(error)))?;
    let mut aliases = Vec::new();
    if let Some(scid) = string(raw, "short_channel_id")? {
        aliases.push(alias(scid)?);
    }
    if let Some(value) = raw.get("alias") {
        let value = value
            .as_object()
            .ok_or(Error::InvalidField("alias", Cause::Rejected))?;
        for field in ["local", "remote"] {
            if let Some(value) = string(value, field)? {
                aliases.push(alias(value)?);
            }
        }
    }
    aliases.sort_unstable();
    aliases.dedup();
    Ok(Some(ClnChannelIdentity {
        channel_id,
        aliases,
    }))
}

fn alias(value: &str) -> Result<String, Error> {
    let mut parts = value.split('x');
    for maximum in [0xff_ffff_u64, 0xff_ffff, 0xffff] {
        let part = parts
            .next()
            .ok_or(Error::InvalidField("channel alias", Cause::Rejected))?;
        let parsed = part
            .parse::<u64>()
            .map_err(|error| Error::InvalidField("channel alias", Cause::from(error)))?;
        if parsed > maximum || parsed.to_string() != part {
            return Err(Error::InvalidField("channel alias", Cause::Rejected));
        }
    }
    if parts.next().is_some() {
        return Err(Error::InvalidField("channel alias", Cause::Rejected));
    }
    Ok(value.into())
}
