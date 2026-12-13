use anyhow::{bail, Result};
use kanjidic_types::{KanjiEntry, KanjiRecord, Stroke};
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;

// Binary format: kanjidic.bin
//
//  [4]  magic       b"KDIC"
//  [1]  version     5u8 (1 = entries without `parts`, 2 = no parts index,
//                   3 = parts index with names, 4 = no strokes; all still
//                   readable)
//       entries     section of postcard `KanjiRecord`s
//  [4]  parts_len   u32 LE
//  […]  parts       postcard `PartIndexRecord`: the kanji finder's index
//       strokes     section of postcard `Vec<Stroke>`s, from KanjiVG
//
// A section:
//  [4]  count       u32 LE — number of index entries
//  [N×8] index      sorted (codepoint: u32 LE, byte_offset: u32 LE) pairs
//  [4]  data_len    u32 LE
//  […]  data_blob   length-prefixed records (u32 LE len + bytes)

pub fn write_index(
    entries: &[KanjiEntry],
    strokes: &HashMap<char, Vec<Stroke>>,
    output: &Path,
) -> Result<()> {
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let records = entries
        .iter()
        .map(|e| Ok((e.literal, postcard::to_allocvec(&KanjiRecord::from(e))?)))
        .collect::<Result<_>>()?;
    let stroke_records = strokes
        .iter()
        .map(|(&k, s)| Ok((k, postcard::to_allocvec(s)?)))
        .collect::<Result<_>>()?;

    let file = std::fs::File::create(output)?;
    let mut w = std::io::BufWriter::new(file);
    w.write_all(b"KDIC")?;
    w.write_all(&[5u8])?;
    write_section(&mut w, records)?;
    let parts = postcard::to_allocvec(&kanjidic_core::parts::build_index(entries))?;
    w.write_all(&(parts.len() as u32).to_le_bytes())?;
    w.write_all(&parts)?;
    write_section(&mut w, stroke_records)?;
    w.flush()?;
    Ok(())
}

/// Writes `records` as a section, sorted by codepoint for binary search.
fn write_section(w: &mut impl Write, mut records: Vec<(char, Vec<u8>)>) -> Result<()> {
    records.sort_by_key(|(c, _)| *c as u32);
    let mut data: Vec<u8> = Vec::new();
    let mut index: Vec<(u32, u32)> = Vec::with_capacity(records.len());
    for (c, bytes) in &records {
        let Ok(offset) = u32::try_from(data.len()) else {
            bail!("kanjidic section exceeds 4 GiB ({} bytes)", data.len());
        };
        index.push((*c as u32, offset));
        data.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        data.extend_from_slice(bytes);
    }
    w.write_all(&(index.len() as u32).to_le_bytes())?;
    for (cp, off) in &index {
        w.write_all(&cp.to_le_bytes())?;
        w.write_all(&off.to_le_bytes())?;
    }
    w.write_all(&(data.len() as u32).to_le_bytes())?;
    w.write_all(&data)?;
    Ok(())
}
