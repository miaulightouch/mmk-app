//! The contract between the app and its core process: generated types and
//! length-prefixed framing (`u32` little-endian length + protobuf `Envelope`).

use prost::Message;
use std::fmt;
use std::io::{self, Read, Write};

/// Generated types of package `mmk.v1`.
pub mod v1 {
    include!(concat!(env!("OUT_DIR"), "/mmk.v1.rs"));
}

/// The contract major version this crate speaks.
pub const CONTRACT_MAJOR: u32 = v1::ContractVersion::Current as u32;

/// Largest accepted frame body; a longer length means the stream is misaligned.
pub const MAX_FRAME: usize = 16 * 1024 * 1024;

#[derive(Debug)]
pub enum FrameError {
    Io(io::Error),
    /// The announced length exceeds `MAX_FRAME`.
    TooLong(u32),
    /// The stream ended inside a frame.
    Truncated,
    Decode(prost::DecodeError),
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "frame io error: {e}"),
            Self::TooLong(n) => write!(f, "frame length {n} exceeds the {MAX_FRAME} byte limit"),
            Self::Truncated => write!(f, "stream ended inside a frame"),
            Self::Decode(e) => write!(f, "frame decode error: {e}"),
        }
    }
}

impl std::error::Error for FrameError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::Decode(e) => Some(e),
            _ => None,
        }
    }
}

/// Encodes one frame: length prefix followed by the envelope.
pub fn encode_frame(env: &v1::Envelope) -> Vec<u8> {
    let len = env.encoded_len();
    let mut buf = Vec::with_capacity(4 + len);
    buf.extend_from_slice(&(len as u32).to_le_bytes());
    env.encode(&mut buf).expect("Vec grows as needed");
    buf
}

/// Writes one frame. Does not flush; the caller decides when.
pub fn write_frame(w: &mut impl Write, env: &v1::Envelope) -> io::Result<()> {
    w.write_all(&encode_frame(env))
}

/// Reads fully, returning how many bytes arrived before EOF.
fn read_up_to(r: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match r.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(filled)
}

/// Reads one frame. EOF exactly at a frame boundary is `Ok(None)`; EOF inside
/// a frame is `Truncated`.
pub fn read_frame(r: &mut impl Read) -> Result<Option<v1::Envelope>, FrameError> {
    let mut head = [0u8; 4];
    match read_up_to(r, &mut head).map_err(FrameError::Io)? {
        0 => return Ok(None),
        4 => {}
        _ => return Err(FrameError::Truncated),
    }
    let len = u32::from_le_bytes(head);
    if len as usize > MAX_FRAME {
        return Err(FrameError::TooLong(len));
    }
    let mut body = vec![0u8; len as usize];
    if read_up_to(r, &mut body).map_err(FrameError::Io)? < body.len() {
        return Err(FrameError::Truncated);
    }
    v1::Envelope::decode(&body[..])
        .map(Some)
        .map_err(FrameError::Decode)
}
#[cfg(test)]
mod tests {
    use super::v1::envelope::Body as EnvBody;
    use super::v1::event::Body as EventBody;
    use super::v1::fact::Body as FactBody;
    use super::v1::request::Body as ReqBody;
    use super::*;
    use prost::Message;

    fn golden() -> v1::Envelope {
        v1::Envelope {
            body: Some(EnvBody::Event(v1::Event {
                body: Some(EventBody::Facts(v1::FactBatch {
                    sent_unix_ns: 1_700_000_000_123_456_789,
                    facts: vec![v1::Fact {
                        ts_ns: -5,
                        body: Some(FactBody::Synthetic(v1::SyntheticFact {
                            seq: 42,
                            pad: vec![0xAB; 3],
                        })),
                    }],
                })),
            })),
        }
    }

    fn batch_with_pad(n: usize) -> v1::Envelope {
        v1::Envelope {
            body: Some(EnvBody::Event(v1::Event {
                body: Some(EventBody::Facts(v1::FactBatch {
                    sent_unix_ns: 0,
                    facts: vec![v1::Fact {
                        ts_ns: 0,
                        body: Some(FactBody::Synthetic(v1::SyntheticFact {
                            seq: 0,
                            pad: vec![0; n],
                        })),
                    }],
                })),
            })),
        }
    }

    #[test]
    fn contract_major_is_one() {
        assert_eq!(CONTRACT_MAJOR, 1);
    }

    #[test]
    fn frame_round_trips() {
        let env = v1::Envelope {
            body: Some(EnvBody::Request(v1::Request {
                id: 7,
                body: Some(ReqBody::Ping(v1::Ping {})),
            })),
        };
        let bytes = encode_frame(&env);
        let len = (bytes.len() - 4) as u32;
        assert_eq!(bytes[..4], len.to_le_bytes());
        assert_eq!(read_frame(&mut &bytes[..]).unwrap(), Some(env.clone()));

        let mut out = Vec::new();
        write_frame(&mut out, &env).unwrap();
        assert_eq!(out, bytes);
    }

    #[test]
    fn eof_at_boundary_is_none() {
        assert!(matches!(read_frame(&mut &[][..]), Ok(None)));
    }

    #[test]
    fn eof_inside_length_or_body_is_truncated() {
        assert!(matches!(
            read_frame(&mut &[1u8, 0][..]),
            Err(FrameError::Truncated)
        ));
        assert!(matches!(
            read_frame(&mut &[5u8, 0, 0, 0, 1][..]),
            Err(FrameError::Truncated)
        ));
    }

    #[test]
    fn length_over_max_is_rejected_without_reading_body() {
        let len = (MAX_FRAME as u32 + 1).to_le_bytes();
        match read_frame(&mut &len[..]) {
            Err(FrameError::TooLong(n)) => assert_eq!(n, 16_777_217),
            other => panic!("expected TooLong, got {other:?}"),
        }
    }

    #[test]
    fn length_at_max_is_accepted() {
        // Find the pad size that makes the encoded body exactly MAX_FRAME bytes.
        let base = batch_with_pad(0).encoded_len();
        let (env, _) = (0..64)
            .map(|extra| MAX_FRAME - base - extra)
            .map(|n| (batch_with_pad(n), n))
            .find(|(e, _)| e.encoded_len() == MAX_FRAME)
            .expect("a pad size that hits MAX_FRAME exactly");
        let bytes = encode_frame(&env);
        assert_eq!(bytes.len(), 4 + MAX_FRAME);
        assert!(matches!(read_frame(&mut &bytes[..]), Ok(Some(_))));
    }

    #[test]
    fn zero_length_is_an_empty_envelope() {
        assert_eq!(
            read_frame(&mut &[0u8, 0, 0, 0][..]).unwrap(),
            Some(v1::Envelope::default())
        );
    }

    #[test]
    fn golden_file_matches_encoding() {
        let encoded = golden().encode_to_vec();
        if std::env::var_os("MMK_WRITE_GOLDEN").is_some() {
            std::fs::write(
                concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/envelope.bin"),
                &encoded,
            )
            .unwrap();
        }
        assert_eq!(encoded, include_bytes!("../testdata/envelope.bin"));
    }
}
