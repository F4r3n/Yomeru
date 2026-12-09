//! Example audio: each example spoken by VOICEVOX (`cargo xtask
//! grammar-audio`) into an Opus file named by a hash of how it sounds, so a
//! file never changes and caches forever.

/// VOICEVOX speaker ids: 冥鳴ひまり and 青山龍星.
pub const HIMARI: u32 = 14;
pub const RYUSEI: u32 = 13;

/// Opus bitrate of the files, in kbps.
pub const BITRATE_KBPS: u32 = 32;

/// Bump to remake every file after changing how they are made.
const RECIPE: &str = "v1";

/// The voice of an entry's `index`-th example: the two take turns.
pub fn voice(index: usize) -> u32 {
    if index.is_multiple_of(2) {
        HIMARI
    } else {
        RYUSEI
    }
}

/// The file `text` spoken by `voice` is stored as.
pub fn file_name(voice: u32, text: &str) -> String {
    let key = format!("{RECIPE}\0{voice}\0{BITRATE_KBPS}\0{text}");
    format!("{:016x}.opus", fnv1a(key.as_bytes()))
}

/// FNV-1a 64: stable across Rust versions, unlike `DefaultHasher`.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_stable() {
        // A changed name orphans every generated file: bump RECIPE instead.
        assert_eq!(
            file_name(HIMARI, "座ってもいいですか。"),
            "dd3a4a5a74674634.opus"
        );
        assert_ne!(
            file_name(HIMARI, "座ってもいいですか。"),
            file_name(RYUSEI, "座ってもいいですか。")
        );
        assert_eq!(voice(0), HIMARI);
        assert_eq!(voice(1), RYUSEI);
    }
}
