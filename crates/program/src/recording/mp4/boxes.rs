use super::{Track, VIDEO_SCALE, config::Config};

#[derive(Default)]
struct Boxes(Vec<u8>);
impl Boxes {
    fn start(&mut self, kind: &[u8; 4]) -> usize {
        let pos = self.0.len();
        self.u32(0);
        self.bytes(kind);
        pos
    }
    fn full(&mut self, kind: &[u8; 4], version_flags: u32) -> usize {
        let pos = self.start(kind);
        self.u32(version_flags);
        pos
    }
    fn patch(&mut self, pos: usize, n: usize) {
        self.0[pos..pos + 4].copy_from_slice(&(n as u32).to_be_bytes());
    }
    fn end(&mut self, start: usize) {
        self.patch(start, self.0.len() - start);
    }
    fn bytes(&mut self, bytes: &[u8]) {
        self.0.extend_from_slice(bytes);
    }
    fn zero(&mut self, n: usize) {
        self.0.resize(self.0.len() + n, 0);
    }
    fn u16(&mut self, n: u16) {
        self.bytes(&n.to_be_bytes());
    }
    fn u32(&mut self, n: u32) {
        self.bytes(&n.to_be_bytes());
    }
    fn u64(&mut self, n: u64) {
        self.bytes(&n.to_be_bytes());
    }
    fn matrix(&mut self) {
        for v in [65536, 0, 0, 0, 65536, 0, 0, 0, 1 << 30] {
            self.u32(v);
        }
    }
    fn video_entry(&mut self, cfg: &Config<'_>) {
        let avc = self.start(b"avc1");
        self.zero(6);
        self.u16(1);
        self.zero(16);
        self.u16(cfg.width);
        self.u16(cfg.height);
        self.u32(72 << 16);
        self.u32(72 << 16);
        self.u32(0);
        self.u16(1);
        self.zero(32);
        self.u16(24);
        self.u16(0xffff);
        let extra = self.start(b"avcC");
        self.bytes(cfg.avcc);
        self.end(extra);
        self.end(avc);
    }
    fn audio_entry(&mut self, cfg: &Config<'_>) {
        let audio = self.start(b"mp4a");
        self.zero(6);
        self.u16(1);
        self.zero(8);
        self.u16(cfg.channels);
        self.u16(16);
        self.zero(4);
        self.u32(cfg.rate << 16);
        let esds = self.full(b"esds", 0);
        // AudioSpecificConfig is capped at 64 bytes so descriptor lengths
        // fit the one-byte form, including the enclosing ES_Descriptor.
        let n = cfg.asc.len() as u8;
        self.bytes(&[3, 23 + n, 0, 2, 0, 4, 15 + n, 0x40, 0x15]);
        self.zero(11);
        self.bytes(&[5, n]);
        self.bytes(cfg.asc);
        self.bytes(&[6, 1, 2]);
        self.end(esds);
        self.end(audio);
    }
    fn audio_edit(&mut self) {
        // One open-ended, unit-rate edit. Packet zero belongs at media
        // time zero. A fragmented movie need not know its duration yet.
        let edts = self.start(b"edts");
        let elst = self.full(b"elst", 0);
        self.u32(1);
        self.u32(0);
        self.u32(0);
        self.u32(1 << 16);
        self.end(elst);
        self.end(edts);
    }
    fn audio_roll_description(&mut self) {
        // One AAC access unit of decoder preroll, not another request to
        // trim the already timestamped audio. Index 1 is track-wide.
        let sgpd = self.full(b"sgpd", 1 << 24);
        self.bytes(b"roll");
        self.u32(2);
        self.u32(1);
        self.bytes(&(-1i16).to_be_bytes());
        self.end(sgpd);
    }
    fn track(&mut self, id: u32, cfg: &Config<'_>, explicit: bool) {
        let video = id == 1;
        let trak = self.start(b"trak");
        let tkhd = self.full(b"tkhd", 7);
        self.zero(8);
        self.u32(id);
        self.zero(16);
        self.zero(4);
        self.u16(if video { 0 } else { 256 });
        self.zero(2);
        self.matrix();
        self.u32(if video { u32::from(cfg.width) << 16 } else { 0 });
        self.u32(if video {
            u32::from(cfg.height) << 16
        } else {
            0
        });
        self.end(tkhd);
        if !video && explicit {
            self.audio_edit();
        }
        let mdia = self.start(b"mdia");
        let mdhd = self.full(b"mdhd", 0);
        self.zero(8);
        self.u32(if video { VIDEO_SCALE } else { cfg.rate });
        self.u32(0);
        self.u16(0x55c4);
        self.u16(0);
        self.end(mdhd);
        let hdlr = self.full(b"hdlr", 0);
        self.u32(0);
        self.bytes(if video { b"vide" } else { b"soun" });
        self.zero(12);
        self.bytes(if video { b"Video\0" } else { b"Audio\0" });
        self.end(hdlr);
        let minf = self.start(b"minf");
        if video {
            let vmhd = self.full(b"vmhd", 1);
            self.zero(8);
            self.end(vmhd);
        } else {
            let smhd = self.full(b"smhd", 0);
            self.zero(4);
            self.end(smhd);
        }
        let dinf = self.start(b"dinf");
        let dref = self.full(b"dref", 0);
        self.u32(1);
        let url = self.full(b"url ", 1);
        self.end(url);
        self.end(dref);
        self.end(dinf);
        let stbl = self.start(b"stbl");
        let stsd = self.full(b"stsd", 0);
        self.u32(1);
        if video {
            self.video_entry(cfg);
        } else {
            self.audio_entry(cfg);
        }
        self.end(stsd);
        for name in [b"stts", b"stsc", b"stsz", b"stco"] {
            let child = self.full(name, 0);
            if name == b"stsz" {
                self.u32(0);
            }
            self.u32(0);
            self.end(child);
        }
        if !video && explicit {
            self.audio_roll_description();
            // The initial sample table is empty. The mapping for each
            // nonempty audio run follows its trun, inside the same traf.
            let sbgp = self.full(b"sbgp", 0);
            self.bytes(b"roll");
            self.u32(0);
            self.end(sbgp);
        }
        self.end(stbl);
        self.end(minf);
        self.end(mdia);
        self.end(trak);
    }
    fn traf(&mut self, id: u32, track: &Track) -> Option<usize> {
        let first = track.samples.first()?;
        let traf = self.start(b"traf");
        let tfhd = self.full(b"tfhd", 0x020000); // default-base-is-moof
        self.u32(id);
        self.end(tfhd);
        let tfdt = self.full(b"tfdt", 1 << 24);
        self.u64(first.dts);
        self.end(tfdt);
        let trun = self.full(b"trun", if id == 1 { 0x01000f01 } else { 0x00000701 });
        self.u32(track.samples.len() as u32);
        let offset = self.0.len();
        self.u32(0);
        for sample in &track.samples {
            self.u32(sample.duration);
            self.u32(sample.size);
            self.u32(if sample.sync {
                0x0200_0000
            } else {
                0x0101_0000
            });
            if id == 1 {
                self.u32(sample.cts as u32);
            }
        }
        self.end(trun);
        if id == 2 {
            self.bytes(&audio_group(track.samples.len() as u32));
        }
        self.end(traf);
        Some(offset)
    }
}

/// Group every AAC packet in this fragment under track description 1.
/// Do not use a fragment-local description index or alter packet timing.
pub(in crate::recording) fn audio_group(count: u32) -> [u8; 28] {
    let mut bytes = *b"\x00\x00\x00\x1csbgp\0\0\0\0roll\0\0\0\x01\0\0\0\0\0\0\0\x01";
    bytes[20..24].copy_from_slice(&count.to_be_bytes());
    bytes
}

pub(super) fn init(cfg: &Config<'_>, out: &mut Vec<u8>, explicit: bool) -> usize {
    let mut b = Boxes::default();
    let ftyp = b.start(b"ftyp");
    b.bytes(b"iso6");
    b.u32(1);
    b.bytes(b"iso6isomavc1mp41");
    b.end(ftyp);
    let moov = b.start(b"moov");
    let mvhd = b.full(b"mvhd", 0);
    b.zero(8);
    b.u32(1000);
    b.u32(0);
    b.u32(65536);
    b.u16(256);
    b.zero(10);
    b.matrix();
    b.zero(24);
    b.u32(3);
    b.end(mvhd);
    b.track(1, cfg, explicit);
    b.track(2, cfg, explicit);
    let mvex = b.start(b"mvex");
    let mehd = b.full(b"mehd", 0);
    let duration = b.0.len();
    b.u32(0);
    b.end(mehd);
    for id in 1..=2 {
        let trex = b.full(b"trex", 0);
        b.u32(id);
        b.u32(1);
        b.zero(12);
        b.end(trex);
    }
    b.end(mvex);
    b.end(moov);
    out.extend_from_slice(&b.0);
    duration
}

pub(super) fn fragment(sequence: u32, video: &Track, audio: &Track, out: &mut Vec<u8>) {
    let mut b = Boxes::default();
    let moof = b.start(b"moof");
    let mfhd = b.full(b"mfhd", 0);
    b.u32(sequence);
    b.end(mfhd);
    let v = b.traf(1, video);
    let a = b.traf(2, audio);
    b.end(moof);
    let start = b.0.len() + 8;
    if let Some(v) = v {
        b.patch(v, start);
    }
    if let Some(a) = a {
        b.patch(a, start + video.data.len());
    }
    b.u32((8 + video.data.len() + audio.data.len()) as u32);
    b.bytes(b"mdat");
    out.extend_from_slice(&b.0);
    out.extend_from_slice(&video.data);
    out.extend_from_slice(&audio.data);
}

pub(in crate::recording) fn index(entries: &[(u64, u64)], out: &mut Vec<u8>) {
    if entries.is_empty() {
        return;
    }
    let mut b = Boxes::default();
    let mfra = b.start(b"mfra");
    let tfra = b.full(b"tfra", 1 << 24);
    b.u32(1);
    b.u32(0);
    b.u32(entries.len() as u32);
    for &(time, offset) in entries {
        b.u64(time);
        b.u64(offset);
        b.bytes(&[1, 1, 1]);
    }
    b.end(tfra);
    let mfro = b.full(b"mfro", 0);
    b.u32((b.0.len() + 4) as u32);
    b.end(mfro);
    b.end(mfra);
    out.extend_from_slice(&b.0);
}
