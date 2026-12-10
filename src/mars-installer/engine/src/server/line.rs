use std::io;

use tokio::io::AsyncRead;
use tokio::io::AsyncReadExt;
use zeroize::Zeroize;
use zeroize::Zeroizing;

#[derive(Debug, thiserror::Error)]
pub(super) enum LineError {
    #[error("a line longer than {limit} bytes")]
    TooLong { limit: usize },
    #[error("the peer went away in the middle of a line")]
    CutOff,
    #[error(transparent)]
    Read(#[from] io::Error),
}

pub(super) struct LineReader<R> {
    source: R,
    buffer: Zeroizing<Vec<u8>>,
    filled: usize,
    last_line: Option<usize>,
}

impl<R: AsyncRead + Unpin> LineReader<R> {
    pub(super) fn new(source: R, limit: usize) -> Self {
        Self {
            source,
            buffer: Zeroizing::new(vec![0; limit + 1]),
            filled: 0,
            last_line: None,
        }
    }

    pub(super) async fn next_line(&mut self) -> Result<Option<&[u8]>, LineError> {
        self.forget_last_line();
        loop {
            if let Some(end) = self.buffer[..self.filled]
                .iter()
                .position(|byte| *byte == b'\n')
            {
                self.last_line = Some(end);
                return Ok(Some(&self.buffer[..end]));
            }
            if self.filled == self.buffer.len() {
                return Err(LineError::TooLong {
                    limit: self.buffer.len() - 1,
                });
            }
            let read = self.source.read(&mut self.buffer[self.filled..]).await?;
            if read == 0 {
                return if self.filled == 0 {
                    Ok(None)
                } else {
                    Err(LineError::CutOff)
                };
            }
            self.filled += read;
        }
    }

    fn forget_last_line(&mut self) {
        let Some(end) = self.last_line.take() else {
            return;
        };
        let taken = end + 1;
        self.buffer.copy_within(taken..self.filled, 0);
        self.filled -= taken;
        self.buffer[self.filled..].zeroize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn lines_of(input: &[u8], limit: usize) -> (Vec<String>, Option<LineError>) {
        let mut reader = LineReader::new(input, limit);
        let mut lines = Vec::new();
        loop {
            match reader.next_line().await {
                Ok(Some(line)) => lines.push(String::from_utf8(line.to_vec()).unwrap()),
                Ok(None) => return (lines, None),
                Err(error) => return (lines, Some(error)),
            }
        }
    }

    #[tokio::test]
    async fn lines_end_at_newlines() {
        let (lines, error) = lines_of(b"{\"t\":1}\n\n{\"t\":22}\n", 16).await;
        assert_eq!(lines, ["{\"t\":1}", "", "{\"t\":22}"]);
        assert!(error.is_none());
    }

    #[tokio::test]
    async fn a_line_cut_off_by_the_peer_is_an_error_not_a_message() {
        let (lines, error) = lines_of(b"{\"t\":1}\n{\"t\":", 16).await;
        assert_eq!(lines, ["{\"t\":1}"]);
        assert!(matches!(error, Some(LineError::CutOff)));
    }

    #[tokio::test]
    async fn a_line_over_the_limit_stops_reading() {
        let (lines, error) = lines_of(b"0123456789\n0123456789012\n", 10).await;
        assert_eq!(lines, ["0123456789"]);
        assert!(matches!(error, Some(LineError::TooLong { limit: 10 })));
    }

    #[tokio::test]
    async fn a_read_line_leaves_no_copy_behind_in_the_buffer() {
        let mut reader = LineReader::new(&b"secret-one\nok\n"[..], 32);
        assert_eq!(reader.next_line().await.unwrap(), Some(&b"secret-one"[..]));
        assert_eq!(reader.next_line().await.unwrap(), Some(&b"ok"[..]));
        reader.forget_last_line();
        assert!(reader.buffer.iter().all(|byte| *byte == 0));
    }
}
