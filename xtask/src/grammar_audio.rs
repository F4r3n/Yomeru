//! Grammar example audio: every example of `data/grammar.toml` spoken by a
//! VOICEVOX engine and encoded to Opus, under the name `grammar.bin` gives
//! it ([`grammar_core::audio`]). A run only makes what is missing.

pub mod check;

use anyhow::{bail, Context, Result};
use grammar_core::audio;
use std::collections::{BTreeMap, HashSet};
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

/// One file to make: an example's plain text in one voice.
struct Clip {
    text: String,
    voice: u32,
}

/// What `grammar-audio` does.
pub enum Mode<'a> {
    /// Make the missing files, at most `limit`.
    Make {
        out_dir: &'a Path,
        limit: Option<usize>,
    },
    /// List the examples the engine may misread.
    Check(check::Paths<'a>),
}

pub fn run(root: &Path, engine: &str, mode: Mode<'_>) -> Result<()> {
    let engine = engine.trim_end_matches('/');
    let version = ureq::get(&format!("{engine}/version"))
        .call()
        .with_context(|| {
            format!(
                "no VOICEVOX engine at {engine}; start one with\n  podman run -d --rm --name voicevox \
                 -p 127.0.0.1:50021:50021 docker.io/voicevox/voicevox_engine:cpu-latest"
            )
        })?
        .into_body()
        .read_to_string()?;
    eprintln!("VOICEVOX {} at {engine}", version.trim().trim_matches('"'));

    let src = root.join("data/grammar.toml");
    let text =
        std::fs::read_to_string(&src).with_context(|| format!("reading {}", src.display()))?;
    let compiled = grammar_core::compile(&text).context("compiling data/grammar.toml")?;
    let dict = grammar_core::GrammarDict::from_bytes(&compiled.bytes)?;
    let (out_dir, limit) = match mode {
        Mode::Make { out_dir, limit } => (out_dir, limit),
        Mode::Check(paths) => return check::run(engine, &dict, &paths),
    };

    // Each file's clip once: a sentence two entries share is made once.
    let mut examples = 0;
    let mut clips = BTreeMap::new();
    for entry in dict.entries() {
        for (i, ex) in entry.examples.iter().enumerate() {
            examples += 1;
            let clip = Clip {
                text: if ex.say.is_empty() {
                    grammar_core::types::plain(&ex.ja)
                } else {
                    ex.say.clone()
                },
                voice: audio::voice(i),
            };
            clips.entry(ex.audio.clone()).or_insert(clip);
        }
    }

    std::fs::create_dir_all(out_dir).with_context(|| format!("creating {}", out_dir.display()))?;
    let missing: Vec<_> = clips
        .iter()
        .filter(|(name, _)| !out_dir.join(name).exists())
        .collect();
    let todo = limit.map_or(missing.len(), |n| n.min(missing.len()));
    eprintln!(
        "{examples} examples, {} files, {} missing{}",
        clips.len(),
        missing.len(),
        if todo < missing.len() {
            format!(", making {todo}")
        } else {
            String::new()
        }
    );

    for (done, (name, clip)) in missing.iter().take(todo).enumerate() {
        let wav =
            synthesize(engine, clip).with_context(|| format!("synthesizing {:?}", clip.text))?;
        encode(&wav, &out_dir.join(name)).with_context(|| format!("encoding {:?}", clip.text))?;
        if (done + 1) % 50 == 0 || done + 1 == todo {
            eprintln!("  {}/{todo}", done + 1);
        }
    }

    if limit.is_none() {
        prune(out_dir, &clips.keys().map(String::as_str).collect())?;
    }
    Ok(())
}

/// The engine's WAV for one clip.
fn synthesize(engine: &str, clip: &Clip) -> Result<Vec<u8>> {
    let voice = clip.voice.to_string();
    let query = ureq::post(&format!("{engine}/audio_query"))
        .query("text", &clip.text)
        .query("speaker", &voice)
        .send_empty()?
        .into_body()
        .read_to_string()?;
    let mut wav = Vec::new();
    ureq::post(&format!("{engine}/synthesis"))
        .query("speaker", &voice)
        .header("Content-Type", "application/json")
        .send(&query)?
        .into_body()
        .into_reader()
        .read_to_end(&mut wav)?;
    Ok(wav)
}

/// WAV → mono Opus through ffmpeg, written beside `out` then renamed so an
/// interrupted run leaves no half file.
fn encode(wav: &[u8], out: &Path) -> Result<()> {
    let tmp = out.with_extension("opus.part");
    let mut child = Command::new("ffmpeg")
        .args([
            "-loglevel",
            "error",
            "-y",
            "-f",
            "wav",
            "-i",
            "pipe:0",
            "-ac",
            "1",
            "-c:a",
            "libopus",
        ])
        .args(["-b:a", &format!("{}k", audio::BITRATE_KBPS), "-f", "opus"])
        .arg(&tmp)
        .stdin(Stdio::piped())
        .spawn()
        .context("running ffmpeg (is it installed?)")?;
    child.stdin.take().context("ffmpeg stdin")?.write_all(wav)?;
    let status = child.wait()?;
    if !status.success() {
        bail!("ffmpeg failed: {status}");
    }
    std::fs::rename(&tmp, out).with_context(|| format!("moving {} into place", tmp.display()))
}

/// Deletes the `.opus` files no example uses anymore.
fn prune(out_dir: &Path, keep: &HashSet<&str>) -> Result<()> {
    let mut removed = 0;
    for item in std::fs::read_dir(out_dir)? {
        let path = item?.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.ends_with(".opus") && !keep.contains(name) {
            std::fs::remove_file(&path).with_context(|| format!("removing {}", path.display()))?;
            removed += 1;
        }
    }
    if removed > 0 {
        eprintln!("Removed {removed} unused files");
    }
    Ok(())
}
