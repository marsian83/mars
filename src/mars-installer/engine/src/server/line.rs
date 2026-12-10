use std::io;

use tokio::io::AsyncBufRead;
use tokio::io::AsyncBufReadExt;

#[derive(Debug, thiserror::Error)]
pub(super) enum LineError {
    #[error("a line longer than {limit} bytes")]
    TooLong { limit: usize },
    #[error("the peer went away in the middle of a line")]
    CutOff,
    #[error(transparent)]
    Read(#[from] io::Error),
}

pub(super) async fn read_bounded_line<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    line: &mut Vec<u8>,
    limit: usize,
) -> Result<bool, LineError> {
    loop {
        let chunk = reader.fill_buf().await?;
        if chunk.is_empty() {
            return if line.is_empty() {
                Ok(false)
            } else {
                Err(LineError::CutOff)
            };
        }
        let (taken, ended) = match chunk.iter().position(|byte| *byte == b'\n') {
            Some(end) => (end + 1, true),
            None => (chunk.len(), false),
        };
        let kept = if ended { taken - 1 } else { taken };
        if line.len() + kept > limit {
            return Err(LineError::TooLong { limit });
        }
        line.extend_from_slice(&chunk[..kept]);
        reader.consume(taken);
        if ended {
            return Ok(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::mem;

    use tokio::io::BufReader;

    use super::*;

    async fn lines_of(input: &[u8], limit: usize) -> (Vec<String>, Option<LineError>) {
        let mut reader = BufReader::with_capacity(4, input);
        let mut lines = Vec::new();
        let mut line = Vec::new();
        loop {
            match read_bounded_line(&mut reader, &mut line, limit).await {
                Ok(true) => lines.push(String::from_utf8(mem::take(&mut line)).unwrap()),
                Ok(false) => return (lines, None),
                Err(error) => return (lines, Some(error)),
            }
        }
    }

    #[tokio::test]
    async fn lines_end_at_newlines_across_small_reads() {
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
}
