#![doc = r" Stream wrapper that enforces per-epoch read and write byte budgets."]
use std::{
    io,
    num::TryFromIntError,
    pin::Pin,
    task::{Context, Poll},
};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

pub(crate) const READ_AHEAD_RESERVE: usize = 4096;

pub(crate) struct BudgetedIo<S> {
    inner: S,
    read_remaining: usize,
    write_remaining: usize,
    total_read: u64,
    total_written: u64,
}

impl<S> BudgetedIo<S> {
    pub(crate) const fn new(inner: S, read_limit: usize, write_limit: usize) -> Self {
        Self {
            inner,
            read_remaining: read_limit,
            write_remaining: write_limit,
            total_read: 0,
            total_written: 0,
        }
    }

    pub(crate) fn begin_epoch(&mut self, read_limit: usize, write_limit: usize) -> io::Result<()> {
        self.read_remaining = read_limit
            .checked_sub(READ_AHEAD_RESERVE)
            .ok_or_else(limit_error)?;
        self.write_remaining = write_limit;
        Ok(())
    }

    pub(crate) const fn totals(&self) -> (u64, u64) {
        (self.total_read, self.total_written)
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for BudgetedIo<S> {
    fn poll_read(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        output: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if this.read_remaining == 0 {
            return Poll::Ready(Err(limit_error()));
        }
        let permitted = output
            .remaining()
            .min(this.read_remaining)
            .min(READ_AHEAD_RESERVE);
        if permitted == 0 {
            return Poll::Ready(Ok(()));
        }
        let mut temporary = [0_u8; READ_AHEAD_RESERVE];
        let Some(permitted_buffer) = temporary.get_mut(..permitted) else {
            return Poll::Ready(Err(limit_error()));
        };
        let mut limited = ReadBuf::new(permitted_buffer);
        match Pin::new(&mut this.inner).poll_read(context, &mut limited) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Err(error)) => Poll::Ready(Err(error)),
            Poll::Ready(Ok(())) => {
                let bytes = limited.filled();
                this.read_remaining = this
                    .read_remaining
                    .checked_sub(bytes.len())
                    .ok_or_else(limit_error)?;
                this.total_read = this
                    .total_read
                    .checked_add(u64::try_from(bytes.len()).map_err(conversion_error)?)
                    .ok_or_else(limit_error)?;
                output.put_slice(bytes);
                Poll::Ready(Ok(()))
            }
        }
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for BudgetedIo<S> {
    fn poll_write(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        input: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        if this.write_remaining == 0 {
            return Poll::Ready(Err(limit_error()));
        }
        let permitted = input.len().min(this.write_remaining);
        let Some(permitted_input) = input.get(..permitted) else {
            return Poll::Ready(Err(limit_error()));
        };
        match Pin::new(&mut this.inner).poll_write(context, permitted_input) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Err(error)) => Poll::Ready(Err(error)),
            Poll::Ready(Ok(bytes)) => {
                this.write_remaining = this
                    .write_remaining
                    .checked_sub(bytes)
                    .ok_or_else(limit_error)?;
                this.total_written = this
                    .total_written
                    .checked_add(u64::try_from(bytes).map_err(conversion_error)?)
                    .ok_or_else(limit_error)?;
                Poll::Ready(Ok(bytes))
            }
        }
    }

    fn poll_flush(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(context)
    }

    fn poll_shutdown(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(context)
    }
}

fn conversion_error(error: TryFromIntError) -> io::Error {
    io::Error::other(error)
}

fn limit_error() -> io::Error {
    io::Error::other("relay byte budget exhausted")
}
