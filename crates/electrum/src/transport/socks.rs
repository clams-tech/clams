#![doc = "SOCKS5 CONNECT over the existing deadline-bound socket, with proxy-side target DNS."]

use super::{Error, deadline_io::DeadlineIo, map_io};
use std::io::{Read, Write};

pub(super) fn connect(stream: &mut DeadlineIo, host: &str, port: u16) -> Result<(), Error> {
    let length = u8::try_from(host.len()).or(Err(Error::InvalidEndpoint))?;
    stream
        .write_all(&[5, 1, 0])
        .map_err(|error| map_io(&error))?;
    let mut selected = [0; 2];
    stream
        .read_exact(&mut selected)
        .map_err(|error| map_io(&error))?;
    if selected != [5, 0] {
        return Err(Error::Transport);
    }
    let mut target = vec![5, 1, 0, 3, length];
    target.extend_from_slice(host.as_bytes());
    target.extend_from_slice(&port.to_be_bytes());
    stream.write_all(&target).map_err(|error| map_io(&error))?;
    let mut response = [0; 4];
    stream
        .read_exact(&mut response)
        .map_err(|error| map_io(&error))?;
    let [5, 0, 0, kind] = response else {
        return Err(Error::Transport);
    };
    let length = match kind {
        1 => 4,
        4 => 16,
        3 => {
            let mut length = [0];
            stream
                .read_exact(&mut length)
                .map_err(|error| map_io(&error))?;
            let [length] = length;
            usize::from(length)
        }
        _ => return Err(Error::Transport),
    };
    let mut address = vec![0; length];
    stream
        .read_exact(&mut address)
        .map_err(|error| map_io(&error))?;
    let mut port = [0; 2];
    stream.read_exact(&mut port).map_err(|error| map_io(&error))
}
