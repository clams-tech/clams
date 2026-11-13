#![doc = r" Reader and writer wrapper that fails once its deadline passes."]
use std::{
    io::{self, IoSlice, IoSliceMut, Read, Write},
    net::TcpStream,
    time::Instant,
};

pub(crate) struct DeadlineIo {
    stream: TcpStream,
    deadline: Instant,
}

impl DeadlineIo {
    pub(super) const fn new(stream: TcpStream, deadline: Instant) -> Self {
        Self { stream, deadline }
    }

    pub(super) const fn get_ref(&self) -> &TcpStream {
        &self.stream
    }

    pub(super) fn set_deadline(&mut self, deadline: Instant) -> io::Result<()> {
        self.deadline = deadline;
        self.remaining()?;
        Ok(())
    }

    fn remaining(&self) -> io::Result<()> {
        let remaining = self
            .deadline
            .checked_duration_since(Instant::now())
            .filter(|duration| !duration.is_zero())
            .ok_or_else(timeout_error)?;
        self.stream.set_read_timeout(Some(remaining))?;
        self.stream.set_write_timeout(Some(remaining))
    }

    fn reject_late<T>(&self, result: io::Result<T>) -> io::Result<T> {
        let value = result?;
        if Instant::now() >= self.deadline {
            Err(timeout_error())
        } else {
            Ok(value)
        }
    }
}

impl Read for DeadlineIo {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.remaining()?;
        let result = self.stream.read(buffer);
        self.reject_late(result)
    }

    fn read_vectored(&mut self, buffers: &mut [IoSliceMut<'_>]) -> io::Result<usize> {
        self.remaining()?;
        let result = self.stream.read_vectored(buffers);
        self.reject_late(result)
    }
}

impl Write for DeadlineIo {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.remaining()?;
        let result = self.stream.write(buffer);
        self.reject_late(result)
    }

    fn write_vectored(&mut self, buffers: &[IoSlice<'_>]) -> io::Result<usize> {
        self.remaining()?;
        let result = self.stream.write_vectored(buffers);
        self.reject_late(result)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.remaining()?;
        let result = self.stream.flush();
        self.reject_late(result)
    }
}

fn timeout_error() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, "operation deadline elapsed")
}
