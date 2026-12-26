//! Validate the FLV AVC envelope once at ingest, before fan-out. A bad
//! upstream keyframe flag must not start a recording or a new publisher.
use bytes::Bytes;
use orange_program::recording::avc::{Format, Picture};
use std::io;

#[derive(Default, Clone, Copy)]
pub(crate) struct Health {
    pub ready: bool,
    pub generation: u64,
    pub corrected: u64,
    pub discarded: u64,
    pub malformed: u64,
}
#[derive(Default)]
pub(super) struct Video {
    config: Option<(Format, Bytes)>,
    pub health: Health,
}

pub(super) struct Accepted {
    pub data: Bytes,
    pub picture: bool,
}

impl Video {
    fn wait(&mut self) {
        if self.health.ready {
            self.health.generation += 1;
            self.health.ready = false;
        }
    }
    fn drop_packet(&mut self, damaged: bool) {
        self.health.discarded += 1;
        if damaged {
            self.health.malformed += 1;
            self.wait();
        }
    }
    fn tag(data: Bytes, expected: u8) -> Bytes {
        if data[0] == expected {
            return data;
        }
        // Only the container flag changes. Keep the composition offset,
        // configuration and every encoded NAL byte as received.
        let mut copy = data
            .try_into_mut()
            .unwrap_or_else(|b| bytes::BytesMut::from(b.as_ref()));
        copy[0] = expected;
        copy.freeze()
    }
    pub(super) fn accept(&mut self, data: Bytes) -> io::Result<Option<Accepted>> {
        let original = data.first().copied();
        let result = self.validate(data)?;
        if let Some(packet) = &result
            && packet.data.first().copied() != original
        {
            self.health.corrected += 1;
        }
        Ok(result)
    }
    fn validate(&mut self, data: Bytes) -> io::Result<Option<Accepted>> {
        if data.len() < 2 || data.len() > 2 * 1024 * 1024 || data[0] & 15 != 7 || data[1] > 2 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "expected FLV AVC video",
            ));
        }
        if data.len() < 5 {
            if data[1] == 0 {
                self.config = None;
            }
            self.drop_packet(true);
            return Ok(None);
        }
        match data[1] {
            0 => {
                let data = Self::tag(data, 0x17);
                let Ok((format, _)) = Format::read(&data) else {
                    self.config = None;
                    self.drop_packet(true);
                    return Ok(None);
                };
                if self
                    .config
                    .as_ref()
                    .is_none_or(|(_, old)| old[5..] != data[5..])
                {
                    self.wait();
                }
                self.config = Some((format, data.clone()));
                Ok(Some(Accepted {
                    data,
                    picture: false,
                }))
            }
            1 => {
                let Some((format, _)) = &self.config else {
                    self.drop_packet(false);
                    return Ok(None);
                };
                let Ok(kind) = format.picture(&data[5..]) else {
                    self.drop_packet(true);
                    return Ok(None);
                };
                if kind == Picture::Idr {
                    self.health.ready = true;
                } else if !self.health.ready {
                    self.drop_packet(false);
                    return Ok(None);
                }
                let flag = if kind == Picture::Idr { 0x17 } else { 0x27 };
                Ok(Some(Accepted {
                    data: Self::tag(data, flag),
                    picture: kind != Picture::Supplemental,
                }))
            }
            _ => {
                self.wait();
                Ok(Some(Accepted {
                    data,
                    picture: false,
                }))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const HEADER: &[u8] = &[
        23, 0, 0, 0, 0, 1, 66, 0, 31, 255, 225, 0, 4, 103, 66, 0, 31, 1, 0, 2, 104, 128,
    ];
    fn packet(flag: u8, kind: u8) -> Bytes {
        Bytes::from(vec![flag, 1, 255, 255, 216, 0, 0, 0, 2, kind, 0x80])
    }
    #[test]
    fn false_keys_cannot_open_the_gate_and_repairs_preserve_composition_offsets() {
        let mut video = Video::default();
        assert!(video.accept(packet(23, 101)).unwrap().is_none());
        video.accept(HEADER.into()).unwrap();
        assert!(video.accept(packet(23, 65)).unwrap().is_none());
        assert!(!video.health.ready);
        let accepted = video.accept(packet(39, 101)).unwrap().unwrap();
        assert_eq!(accepted.data, packet(23, 101));
        assert!(accepted.picture);
        assert_eq!(
            video.accept(packet(23, 65)).unwrap().unwrap().data,
            packet(39, 65)
        );
        let sei = video.accept(packet(23, 6)).unwrap().unwrap();
        assert!(!sei.picture);
        assert_eq!(sei.data[0], 0x27);
        assert_eq!((video.health.corrected, video.health.discarded), (3, 2));
    }
    #[test]
    fn partial_avc_envelopes_do_not_allow_old_configuration_or_false_corrections() {
        let mut video = Video::default();
        video.accept(HEADER.into()).unwrap();
        video.accept(packet(23, 101)).unwrap();
        assert!(
            video
                .accept(Bytes::from_static(&[23, 1, 0]))
                .unwrap()
                .is_none()
        );
        assert!(!video.health.ready);
        assert!(video.accept(packet(23, 101)).unwrap().is_some());
        for raw in [&[39, 0][..], &[39, 0, 0, 0, 0, 1]] {
            assert!(video.accept(Bytes::copy_from_slice(raw)).unwrap().is_none());
            assert!(video.accept(packet(23, 101)).unwrap().is_none());
        }
        assert_eq!(video.health.corrected, 0);
        assert_eq!(video.health.malformed, 3);
    }

    #[test]
    fn damaged_units_and_config_changes_require_a_new_idr() {
        let mut video = Video::default();
        video.accept(HEADER.into()).unwrap();
        video.accept(packet(23, 101)).unwrap();
        video.accept(HEADER.into()).unwrap();
        assert!(video.health.ready);
        assert!(video.accept(packet(23, 101).slice(..10)).unwrap().is_none());
        assert!(!video.health.ready);
        assert!(video.accept(packet(39, 65)).unwrap().is_none());
        video.accept(packet(39, 101)).unwrap();
        let mut changed = HEADER.to_vec();
        changed[8] += 1;
        video.accept(changed.into()).unwrap();
        assert!(!video.health.ready);
        assert_eq!(video.health.generation, 2);
        video.accept(Bytes::from_static(&HEADER[..6])).unwrap();
        assert!(video.accept(packet(23, 101)).unwrap().is_none());
        assert_eq!(video.health.malformed, 2);
        video.accept(HEADER.into()).unwrap();
        video.accept(packet(23, 101)).unwrap();
        assert!(video.health.ready);
    }
}
