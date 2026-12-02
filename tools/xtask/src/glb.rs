use std::{error::Error, fs, path::Path};

pub fn write(path: &Path, doc: &serde_json::Value, mut bin: Vec<u8>) -> Result<(), Box<dyn Error>> {
    let mut header = serde_json::to_vec(doc)?;
    while !header.len().is_multiple_of(4) {
        header.push(b' ');
    }
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let size = u32::try_from(28 + header.len() + bin.len())?;
    let mut out = Vec::with_capacity(size as usize);
    out.extend(b"glTF");
    out.extend(2u32.to_le_bytes());
    out.extend(size.to_le_bytes());
    out.extend((header.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(header);
    out.extend((bin.len() as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(bin);
    fs::write(path, out)?;
    Ok(())
}
