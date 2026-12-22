//! The weights as files: the shipped binary, and the report a training run
//! writes, which names each feature.

use std::fmt::Write as _;

use super::Model;

impl Model {
    /// The weights, one `key\tweight\tname` line each, largest first.
    pub fn to_tsv(&self) -> String {
        let mut rows: Vec<_> = self.w.iter().filter(|(_, w)| w.abs() >= 0.5).collect();
        rows.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
        let mut out = String::new();
        for (k, w) in rows {
            let name = self.names.get(k).map_or("", String::as_str);
            let _ = writeln!(out, "{k}\t{w:.1}\t{name}");
        }
        out
    }

    /// The weights as [`builtin`](super::builtin) reads them: `SEGW`, a `u32` count, then
    /// each `u64` key and `f32` weight (little-endian, by key), the ones
    /// [`Self::to_tsv`] keeps.
    pub fn to_bin(&self) -> Vec<u8> {
        let mut rows: Vec<(u64, f32)> = self
            .w
            .iter()
            .filter(|(_, w)| w.abs() >= 0.5)
            .map(|(&k, &w)| (k, w as f32))
            .collect();
        rows.sort_by_key(|&(k, _)| k);
        let mut out = b"SEGW".to_vec();
        out.extend_from_slice(&u32::try_from(rows.len()).unwrap_or(u32::MAX).to_le_bytes());
        for (k, w) in rows {
            out.extend_from_slice(&k.to_le_bytes());
            out.extend_from_slice(&w.to_le_bytes());
        }
        out
    }

    /// Reads [`Self::to_bin`]'s bytes; none from anything else.
    pub fn from_bin(bytes: &[u8]) -> Self {
        let mut m = Self::default();
        let Some(rest) = bytes.strip_prefix(b"SEGW") else {
            return m;
        };
        let (rows, tail) = rest.get(4..).unwrap_or_default().as_chunks::<12>();
        // A file cut short (or padded) reads as fewer weights: say so in
        // debug builds rather than segment a little worse in silence.
        let count = rest
            .first_chunk::<4>()
            .map_or(0, |c| u32::from_le_bytes(*c) as usize);
        debug_assert!(
            tail.is_empty() && rows.len() == count,
            "segment weights: {} rows of {count}, {} stray bytes",
            rows.len(),
            tail.len()
        );
        for row in rows {
            let (k, w) = row.split_at(8);
            let (Ok(k), Ok(w)) = (k.try_into(), w.try_into()) else {
                continue;
            };
            m.w.insert(u64::from_le_bytes(k), f64::from(f32::from_le_bytes(w)));
        }
        m
    }

    pub fn from_tsv(text: &str) -> Self {
        let mut m = Self::default();
        for line in text.lines() {
            let mut f = line.splitn(3, '\t');
            let (Some(k), Some(w)) = (f.next(), f.next()) else {
                continue;
            };
            let (Ok(k), Ok(w)) = (k.parse::<u64>(), w.parse::<f64>()) else {
                continue;
            };
            m.w.insert(k, w);
            if let Some(name) = f.next() {
                m.names.insert(k, name.to_owned());
            }
        }
        m
    }
}
