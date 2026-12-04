//! Framing of the `files/exec` response body.
//!
//! The body is a sequence of frames, each:
//!
//! ```text
//! +--------+----------------------+-------------------+
//! | kind   | length               | payload           |
//! | 1 byte | 4 bytes, big-endian  | `length` bytes    |
//! +--------+----------------------+-------------------+
//! ```
//!
//! | kind | name     | payload                                   |
//! |------|----------|-------------------------------------------|
//! | 0x01 | `stdout` | raw bytes the program wrote to stdout     |
//! | 0x02 | `stderr` | raw bytes the program wrote to stderr     |
//! | 0x03 | `exit`   | JSON [`crate::ExitStatus`] — final frame  |
//! | 0x04 | `error`  | JSON [`crate::ExecError`] — final frame   |
//!
//! `length` is at most [`MAX_PAYLOAD`]. Data frames may be split anywhere and
//! stdout/stderr frames may interleave; receivers concatenate each stream's
//! payloads in order. Exactly one `exit` or `error` frame ends the body; a
//! body that ends without one, or has bytes after it, or an unknown kind or
//! oversized length, is a protocol error and the exit status is unknown.

use crate::{ExecError, ExitStatus};

/// `Content-Type` of a framed response body.
pub const CONTENT_TYPE: &str = "application/vnd.lodestone.frames";
/// Largest payload of a single frame (1 MiB).
pub const MAX_PAYLOAD: usize = 1024 * 1024;
/// Bytes before the payload.
pub const HEADER_LEN: usize = 5;

pub const KIND_STDOUT: u8 = 0x01;
pub const KIND_STDERR: u8 = 0x02;
pub const KIND_EXIT: u8 = 0x03;
pub const KIND_ERROR: u8 = 0x04;

/// A decoded frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frame {
    Stdout(Vec<u8>),
    Stderr(Vec<u8>),
    Exit(ExitStatus),
    Error(ExecError),
}

impl Frame {
    /// Whether this frame ends the body.
    pub fn is_final(&self) -> bool {
        matches!(self, Self::Exit(_) | Self::Error(_))
    }

    /// Encode as one frame. Data longer than [`MAX_PAYLOAD`] is split into
    /// several frames.
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Self::Stdout(data) => encode_data(KIND_STDOUT, data),
            Self::Stderr(data) => encode_data(KIND_STDERR, data),
            Self::Exit(status) => encode_one(
                KIND_EXIT,
                &serde_json::to_vec(status).expect("exit status serializes"),
            ),
            Self::Error(error) => encode_one(
                KIND_ERROR,
                &serde_json::to_vec(error).expect("exec error serializes"),
            ),
        }
    }
}

fn encode_one(kind: u8, payload: &[u8]) -> Vec<u8> {
    debug_assert!(payload.len() <= MAX_PAYLOAD);
    let mut out = Vec::with_capacity(HEADER_LEN + payload.len());
    out.push(kind);
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(payload);
    out
}

fn encode_data(kind: u8, data: &[u8]) -> Vec<u8> {
    if data.is_empty() {
        return encode_one(kind, data);
    }
    data.chunks(MAX_PAYLOAD)
        .flat_map(|chunk| encode_one(kind, chunk))
        .collect()
}

/// Why a framed body is invalid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameError {
    UnknownKind(u8),
    TooLarge(usize),
    /// An `exit` or `error` payload is not valid JSON of its type.
    BadPayload(String),
    /// Bytes followed the final frame.
    AfterFinal,
    /// The body ended in the middle of a frame or without a final frame.
    Truncated,
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownKind(kind) => write!(formatter, "unknown frame kind 0x{kind:02x}"),
            Self::TooLarge(length) => write!(formatter, "frame of {length} bytes is too large"),
            Self::BadPayload(error) => write!(formatter, "invalid final frame: {error}"),
            Self::AfterFinal => formatter.write_str("data after the final frame"),
            Self::Truncated => formatter.write_str("the stream ended without a final frame"),
        }
    }
}

impl std::error::Error for FrameError {}

/// Incremental decoder: feed body chunks as they arrive with [`push`], take
/// complete frames with [`next_frame`], and call [`finish`] at the end of the
/// body.
///
/// [`push`]: FrameDecoder::push
/// [`next_frame`]: FrameDecoder::next_frame
/// [`finish`]: FrameDecoder::finish
#[derive(Debug, Default)]
pub struct FrameDecoder {
    buffer: Vec<u8>,
    finished: bool,
}

impl FrameDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, chunk: &[u8]) {
        self.buffer.extend_from_slice(chunk);
    }

    /// The next complete frame, `Ok(None)` if more bytes are needed.
    pub fn next_frame(&mut self) -> Result<Option<Frame>, FrameError> {
        if self.finished {
            return if self.buffer.is_empty() {
                Ok(None)
            } else {
                Err(FrameError::AfterFinal)
            };
        }
        if self.buffer.len() < HEADER_LEN {
            return Ok(None);
        }
        let kind = self.buffer[0];
        if !(KIND_STDOUT..=KIND_ERROR).contains(&kind) {
            return Err(FrameError::UnknownKind(kind));
        }
        let length = u32::from_be_bytes([
            self.buffer[1],
            self.buffer[2],
            self.buffer[3],
            self.buffer[4],
        ]) as usize;
        if length > MAX_PAYLOAD {
            return Err(FrameError::TooLarge(length));
        }
        if self.buffer.len() < HEADER_LEN + length {
            return Ok(None);
        }
        let payload: Vec<u8> = self
            .buffer
            .drain(..HEADER_LEN + length)
            .skip(HEADER_LEN)
            .collect();
        let frame = match kind {
            KIND_STDOUT => Frame::Stdout(payload),
            KIND_STDERR => Frame::Stderr(payload),
            KIND_EXIT => Frame::Exit(
                serde_json::from_slice(&payload)
                    .map_err(|error| FrameError::BadPayload(error.to_string()))?,
            ),
            _ => Frame::Error(
                serde_json::from_slice(&payload)
                    .map_err(|error| FrameError::BadPayload(error.to_string()))?,
            ),
        };
        self.finished = frame.is_final();
        Ok(Some(frame))
    }

    /// Call once the body has ended: succeeds only if a final frame was read
    /// and nothing follows it.
    pub fn finish(&self) -> Result<(), FrameError> {
        match (self.finished, self.buffer.is_empty()) {
            (true, true) => Ok(()),
            (true, false) => Err(FrameError::AfterFinal),
            (false, _) => Err(FrameError::Truncated),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_exact_bytes() {
        assert_eq!(
            Frame::Stdout(b"hi".to_vec()).encode(),
            vec![0x01, 0, 0, 0, 2, b'h', b'i']
        );
        let exit = Frame::Exit(ExitStatus {
            success: false,
            code: Some(2),
        })
        .encode();
        assert_eq!(exit[0], KIND_EXIT);
        assert_eq!(&exit[5..], br#"{"success":false,"code":2}"#);
        assert_eq!(
            u32::from_be_bytes(exit[1..5].try_into().unwrap()) as usize,
            exit.len() - 5
        );
    }

    #[test]
    fn decodes_byte_by_byte() {
        let mut body = Frame::Stdout(b"abc".to_vec()).encode();
        body.extend(Frame::Stderr(b"oops".to_vec()).encode());
        body.extend(
            Frame::Exit(ExitStatus {
                success: true,
                code: Some(0),
            })
            .encode(),
        );
        let mut decoder = FrameDecoder::new();
        let mut frames = Vec::new();
        for byte in body {
            decoder.push(&[byte]);
            while let Some(frame) = decoder.next_frame().unwrap() {
                frames.push(frame);
            }
        }
        decoder.finish().unwrap();
        assert_eq!(
            frames,
            vec![
                Frame::Stdout(b"abc".to_vec()),
                Frame::Stderr(b"oops".to_vec()),
                Frame::Exit(ExitStatus {
                    success: true,
                    code: Some(0)
                }),
            ]
        );
    }

    #[test]
    fn splits_large_data() {
        let data = vec![7u8; MAX_PAYLOAD + 10];
        let body = Frame::Stdout(data.clone()).encode();
        let mut decoder = FrameDecoder::new();
        decoder.push(&body);
        let mut joined = Vec::new();
        while let Some(Frame::Stdout(chunk)) = decoder.next_frame().unwrap() {
            joined.extend(chunk);
        }
        assert_eq!(joined, data);
        assert_eq!(decoder.finish(), Err(FrameError::Truncated));
    }

    #[test]
    fn rejects_invalid_bodies() {
        let mut decoder = FrameDecoder::new();
        decoder.push(&[0x09, 0, 0, 0, 0]);
        assert_eq!(decoder.next_frame(), Err(FrameError::UnknownKind(9)));

        let mut decoder = FrameDecoder::new();
        decoder.push(&[0x01, 0xff, 0xff, 0xff, 0xff]);
        assert!(matches!(decoder.next_frame(), Err(FrameError::TooLarge(_))));

        let mut decoder = FrameDecoder::new();
        let mut body = Frame::Error(ExecError {
            message: "x".into(),
        })
        .encode();
        body.extend(Frame::Stdout(b"late".to_vec()).encode());
        decoder.push(&body);
        assert!(matches!(decoder.next_frame(), Ok(Some(Frame::Error(_)))));
        assert_eq!(decoder.next_frame(), Err(FrameError::AfterFinal));
        assert_eq!(decoder.finish(), Err(FrameError::AfterFinal));

        let mut decoder = FrameDecoder::new();
        decoder.push(&[0x01, 0, 0]);
        assert_eq!(decoder.next_frame(), Ok(None));
        assert_eq!(decoder.finish(), Err(FrameError::Truncated));
    }
}
