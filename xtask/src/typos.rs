//! Kyoto University's Japanese Wikipedia Typo Dataset, which the typo check
//! of the Train answers is measured on (`app/core/tests/roles.rs`). It is
//! CC BY-SA 3.0, so it is downloaded, never committed or shipped.
//! <https://nlp.ist.i.kyoto-u.ac.jp/EN/?JWTD>

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{bail, Context, Result};

const URL: &str = "https://nlp.ist.i.kyoto-u.ac.jp/nl-resource/JWTD/jwtd_v2.0.tar.gz";
/// The test set. It comes first in the archive, so its 98 MB, nearly all
/// training set, aren't read to the end.
const ENTRY: &str = "jwtd_v2.0/test.jsonl";
const OUT: &str = "jwtd-test.jsonl";

/// Downloads the test set to `dir`, unless it is there already.
pub fn download(dir: &Path) -> Result<PathBuf> {
    let out = dir.join(OUT);
    if out.exists() {
        eprintln!("{} already exists, skipping download.", out.display());
        return Ok(out);
    }
    eprintln!("Downloading {ENTRY} of {URL} ...");
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(120)))
        .timeout_recv_body(Some(Duration::from_secs(5 * 60)))
        .build()
        .into();
    let mut body = agent
        .get(URL)
        .call()
        .with_context(|| format!("Failed to GET {URL}"))?
        .into_body()
        .into_reader();
    // The server calls the file's own gzip a Content-Encoding, which ureq then
    // undoes: only what still opens as gzip is to be unpacked.
    let mut magic = [0; 2];
    body.read_exact(&mut magic)
        .context("Failed to read the archive")?;
    let body = std::io::Cursor::new(magic).chain(body);
    let tar: Box<dyn Read> = if magic == [0x1f, 0x8b] {
        Box::new(flate2::read::GzDecoder::new(body))
    } else {
        Box::new(body)
    };
    let mut archive = tar::Archive::new(tar);
    for entry in archive.entries()? {
        let mut entry = entry.context("Failed to read the archive")?;
        if entry.path()?.as_ref() != Path::new(ENTRY) {
            continue;
        }
        // Whole before it has its name: a download cut off isn't kept.
        let part = dir.join(format!("{OUT}.part"));
        std::io::copy(&mut entry, &mut std::fs::File::create(&part)?)
            .with_context(|| format!("Failed to write {}", part.display()))?;
        std::fs::rename(&part, &out)?;
        return Ok(out);
    }
    bail!("no {ENTRY} in {URL}")
}
