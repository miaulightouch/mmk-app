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

/// Largest accepted encoded envelope, excluding the four-byte frame prefix.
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
/// Returns `InvalidInput` if the encoded envelope exceeds `MAX_FRAME`.
pub fn encode_frame(env: &v1::Envelope) -> io::Result<Vec<u8>> {
    let len = env.encoded_len();
    if len > MAX_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("frame length {len} exceeds the {MAX_FRAME} byte limit"),
        ));
    }
    let mut buf = Vec::with_capacity(4 + len);
    buf.extend_from_slice(&(len as u32).to_le_bytes());
    env.encode(&mut buf).expect("Vec grows as needed");
    Ok(buf)
}

/// Writes one frame. Does not flush; the caller decides when.
pub fn write_frame(w: &mut impl Write, env: &v1::Envelope) -> io::Result<()> {
    w.write_all(&encode_frame(env)?)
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

    #[test]
    fn content_round_trip() {
        use v1::{content_query::Body as Query, content_reply::Body as Reply};
        let key = v1::ContentKey {
            kind: v1::NameKind::Skill as i32,
            key: "42".into(),
        };
        let cases = [
            (
                Query::Names(v1::NameBatch {
                    keys: vec![key.clone()],
                }),
                Reply::Names(v1::NameResults {
                    items: vec![v1::NameResult {
                        status: v1::ContentStatus::Untranslated as i32,
                        text: Some(String::new()),
                        original_language: Some("ja".into()),
                    }],
                }),
            ),
            (
                Query::Page(v1::PageQuery {
                    kind: v1::PageKind::DailyMission as i32,
                    limit: 1,
                    cursor: "a".into(),
                }),
                Reply::Page(v1::ContentPage {
                    items: vec![],
                    next_cursor: "b".into(),
                }),
            ),
            (
                Query::Parameter(v1::ParameterQuery {
                    kind: v1::ParameterKind::SkillCoefficient as i32,
                    subject: Some(key.clone()),
                    level: Some(0),
                }),
                Reply::Parameter(v1::ParameterResult {
                    origin: v1::ParameterOrigin::Table as i32,
                    value: Some(0.0),
                    source: Some("ref".into()),
                    fit_error: None,
                }),
            ),
            (Query::Icon(key), Reply::Png(vec![0, 255])),
        ];
        let source_generation = 9_007_199_254_740_993;
        for (query, reply) in cases {
            let request = EnvBody::Request(v1::Request {
                id: u64::MAX,
                body: Some(ReqBody::Content(v1::ContentQuery {
                    region: v1::Region::Tw as i32,
                    source_generation,
                    body: Some(query),
                })),
            });
            let response = EnvBody::Response(v1::Response {
                id: u64::MAX,
                body: Some(v1::response::Body::Content(v1::ContentReply {
                    region: v1::Region::Tw as i32,
                    source_generation,
                    revision: u64::MAX,
                    stale_cursor: None,
                    status: v1::ContentStatus::Ok as i32,
                    body: Some(reply),
                })),
            });
            for body in [request, response] {
                let env = v1::Envelope { body: Some(body) };
                let bytes = encode_frame(&env).unwrap();
                assert_eq!(read_frame(&mut &bytes[..]).unwrap(), Some(env));
            }
        }
    }

    fn golden() -> v1::Envelope {
        v1::Envelope {
            body: Some(EnvBody::Event(v1::Event {
                body: Some(EventBody::Facts(v1::FactBatch {
                    facts: vec![v1::Fact {
                        ts_ns: -5,
                        body: Some(FactBody::Synthetic(v1::SyntheticFact {
                            seq: 42,
                            pad: vec![0xAB; 3],
                        })),
                        ..Default::default()
                    }],
                })),
            })),
        }
    }

    fn batch_with_pad(n: usize) -> v1::Envelope {
        v1::Envelope {
            body: Some(EnvBody::Event(v1::Event {
                body: Some(EventBody::Facts(v1::FactBatch {
                    facts: vec![v1::Fact {
                        ts_ns: 0,
                        body: Some(FactBody::Synthetic(v1::SyntheticFact {
                            seq: 0,
                            pad: vec![0; n],
                        })),
                        ..Default::default()
                    }],
                })),
            })),
        }
    }

    fn batch_with_encoded_len(len: usize) -> v1::Envelope {
        let overhead = batch_with_pad(MAX_FRAME).encoded_len() - MAX_FRAME;
        let env = batch_with_pad(len - overhead);
        assert_eq!(env.encoded_len(), len);
        env
    }

    #[test]
    fn combat_hit_round_trips_without_attacker_or_account() {
        let env = v1::Envelope {
            body: Some(EnvBody::Event(v1::Event {
                body: Some(EventBody::Facts(v1::FactBatch {
                    facts: vec![v1::Fact {
                        ts_ns: 31,
                        region: v1::Region::Tw as i32,
                        source_zone: None,
                        personal_zone: None,
                        account_id: None,
                        source_generation: 3,
                        body: Some(FactBody::Hit(v1::Hit {
                            hit_id: 23,
                            revision: 2,
                            target_instance_id: Some(u64::MAX),
                            damage: Some(0),
                            countable: true,
                            ..Default::default()
                        })),
                    }],
                })),
            })),
        };
        let mut bytes = Vec::new();
        write_frame(&mut bytes, &env).unwrap();
        assert_eq!(read_frame(&mut bytes.as_slice()).unwrap(), Some(env));
    }

    #[test]
    fn personal_visit_round_trips_without_live_or_account_scope() {
        let fact = v1::Fact {
            personal_zone: Some(3),
            body: Some(FactBody::Inventory(Default::default())),
            ..Default::default()
        };
        assert_eq!(
            v1::Fact::decode(fact.encode_to_vec().as_slice()).unwrap(),
            fact
        );
    }

    #[test]
    fn legacy_position_has_unknown_teammate_status() {
        let bytes = [0x6a, 9, 8, 42, 16, 0, 29, 0, 0, 160, 63];
        let fact = v1::Fact::decode(&bytes[..]).unwrap();
        assert_eq!(
            fact.body,
            Some(FactBody::CharacterPosition(v1::CharacterPosition {
                instance_id: 42,
                zone_generation: Some(0),
                x: 1.25,
                y: 0.0,
                is_teammate: None,
            }))
        );
        assert!(fact.personal_zone.is_none());
        assert_eq!(fact.encode_to_vec(), bytes);
    }

    #[test]
    fn character_facts_round_trip() {
        use v1::party_roster::Change;

        let fact = |body| v1::Fact {
            ts_ns: 31,
            region: v1::Region::Tw as i32,
            source_zone: None,
            personal_zone: None,
            account_id: None,
            source_generation: 3,
            body: Some(body),
        };
        let roster = |change| {
            fact(FactBody::PartyRoster(v1::PartyRoster {
                zone_generation: u64::MAX,
                local_character_id: "self".into(),
                change: Some(change),
            }))
        };
        let original = v1::FactBatch {
            facts: vec![
                fact(FactBody::Entity(v1::Entity {
                    instance_id: u64::MAX,
                    action: v1::EntityAction::Upsert as i32,
                    kind: v1::EntityKind::Player as i32,
                    ..Default::default()
                })),
                fact(FactBody::CharacterPosition(v1::CharacterPosition {
                    instance_id: u64::MAX,
                    zone_generation: None,
                    x: 0.0,
                    y: -2.5,
                    is_teammate: None,
                })),
                fact(FactBody::Hit(v1::Hit {
                    hit_id: 7,
                    revision: 1,
                    target_instance_id: Some(u64::MAX),
                    damage: Some(0),
                    ..Default::default()
                })),
                fact(FactBody::CharacterPosition(v1::CharacterPosition {
                    instance_id: 42,
                    zone_generation: Some(0),
                    x: 1.25,
                    y: 0.0,
                    is_teammate: None,
                })),
                roster(Change::Snapshot(v1::PartySnapshot {
                    character_ids: vec!["self".into(), "peer".into()],
                })),
                fact(FactBody::CharacterPosition(v1::CharacterPosition {
                    instance_id: u64::MAX,
                    zone_generation: Some(u64::MAX),
                    x: -1.0,
                    y: 2.0,
                    is_teammate: Some(true),
                })),
                roster(Change::Added("third".into())),
                roster(Change::Removed("peer".into())),
                roster(Change::Snapshot(v1::PartySnapshot::default())),
                roster(Change::Invalidated(v1::PartyInvalidated {})),
            ],
        };
        let decoded = v1::FactBatch::decode(original.encode_to_vec().as_slice()).unwrap();
        assert_eq!(decoded, original);
    }

    #[test]
    fn legacy_events_decode_with_generation_zero() {
        let encoded = include_bytes!("../testdata/envelope.bin");
        let Some(EnvBody::Event(v1::Event {
            body: Some(EventBody::Facts(batch)),
        })) = v1::Envelope::decode(&encoded[..]).unwrap().body
        else {
            panic!("expected a fact batch");
        };
        assert_eq!(batch.facts[0].source_generation, 0);
        assert_eq!(batch.facts[0].account_id, None);

        let legacy_capture_ended = [4, 0, 0, 0, 0x1a, 2, 0x2a, 0];
        assert_eq!(
            read_frame(&mut legacy_capture_ended.as_slice()).unwrap(),
            Some(v1::Envelope {
                body: Some(EnvBody::Event(v1::Event {
                    body: Some(EventBody::CaptureEnded(v1::CaptureEnded {
                        source_generation: 0,
                        recording_eof_ns: None,
                    })),
                })),
            }),
        );
    }

    #[test]
    fn source_started_preserves_explicit_recording_and_legacy_absence() {
        #[derive(Clone, PartialEq, Message)]
        struct LegacyStart {
            #[prost(uint64, tag = "1")]
            source_generation: u64,
        }
        let old = LegacyStart {
            source_generation: 1,
        };
        for wire in [vec![8, 1], vec![8, 1, 16, 0], vec![8, 1, 16, 1]] {
            let decoded = v1::SourceStarted::decode(wire.as_slice()).unwrap();
            assert_eq!(decoded.encode_to_vec(), wire);
            assert_eq!(LegacyStart::decode(wire.as_slice()).unwrap(), old);
        }
    }

    #[test]
    fn capture_ended_is_compatible_with_generation_only_messages() {
        #[derive(Clone, PartialEq, Message)]
        struct LegacyCaptureEnded {
            #[prost(uint64, tag = "1")]
            source_generation: u64,
        }

        let legacy = LegacyCaptureEnded {
            source_generation: u64::MAX,
        };
        let old_bytes = legacy.encode_to_vec();
        let old = v1::CaptureEnded::decode(old_bytes.as_slice()).unwrap();
        assert_eq!(old.source_generation, u64::MAX);
        assert_eq!(old.recording_eof_ns, None);
        assert_eq!(old.encode_to_vec(), old_bytes);

        for eof in [0, -1, i64::MAX] {
            let end = v1::CaptureEnded {
                source_generation: u64::MAX,
                recording_eof_ns: Some(eof),
            };
            let encoded = end.encode_to_vec();
            assert_eq!(v1::CaptureEnded::decode(encoded.as_slice()).unwrap(), end);
            assert_eq!(
                LegacyCaptureEnded::decode(encoded.as_slice()).unwrap(),
                legacy
            );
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
        let bytes = encode_frame(&env).unwrap();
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
        let env = batch_with_encoded_len(MAX_FRAME);
        let bytes = encode_frame(&env).unwrap();
        assert_eq!(bytes.len(), 4 + MAX_FRAME);
        assert_eq!(read_frame(&mut bytes.as_slice()).unwrap(), Some(env));
    }

    #[test]
    fn encode_frame_rejects_oversized_envelope_without_writing() {
        let env = batch_with_encoded_len(MAX_FRAME + 1);
        assert_eq!(
            encode_frame(&env).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );

        let mut out = Vec::new();
        assert_eq!(
            write_frame(&mut out, &env).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert!(out.is_empty());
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
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/envelope.bin");
        if std::env::var_os("MMK_WRITE_GOLDEN").is_some() {
            std::fs::write(path, &encoded).unwrap();
        }
        assert_eq!(encoded, std::fs::read(path).unwrap());
    }
}
