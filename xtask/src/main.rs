// Progress output on stderr is the point of this CLI.
#![allow(clippy::print_stderr)]

use anyhow::{anyhow, bail, Context, Result};
use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};
use std::process::Command;

mod grammar_audio;
mod jlpt;
mod typos;

// Upstream URLs + decompressed filenames live in one file so the
// server Dockerfile can pre-fetch the inputs in its own cacheable
// layer (it sources the same file as a shell env file).
const DICT_SOURCES_ENV: &str = include_str!("../dict-sources.env");

fn source(key: &str) -> Result<&'static str> {
    source_opt(key).with_context(|| format!("dict-sources.env missing key `{key}`"))
}

fn source_opt(key: &str) -> Option<&'static str> {
    DICT_SOURCES_ENV
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            line.split_once('=').map(|(k, v)| (k.trim(), v.trim()))
        })
        .find_map(|(k, v)| (k == key).then_some(v))
}

#[derive(Parser)]
#[command(name = "xtask")]
struct Args {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Build both WASM modules (jmdict-wasm and srs-wasm).
    Build {
        #[arg(long, default_value = "release")]
        profile: String,
    },
    /// Download JMdict_e.gz from EDRDG and decompress it.
    DownloadDict {
        /// Directory to save JMdict_e (default: current directory)
        #[arg(short, long)]
        output_dir: Option<PathBuf>,
    },
    /// Build the JMdict binary index from an XML source file.
    BuildDict {
        /// Path to JMdict_e (uncompressed XML)
        #[arg(short, long)]
        input: PathBuf,
        /// Output path (default: extension/data/jmdict.bin)
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Download kanjidic2.xml.gz from EDRDG and decompress it.
    DownloadKanjidic {
        #[arg(short, long)]
        output_dir: Option<PathBuf>,
    },
    /// Build the KANJIDIC2 binary index from an XML source file.
    BuildKanjidic {
        #[arg(short, long)]
        input: PathBuf,
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// KanjiVG XML for kanji parts (default: ./kanjivg.xml, downloaded
        /// if missing)
        #[arg(long, conflicts_with = "no_parts")]
        kanjivg: Option<PathBuf>,
        /// Build without kanji parts, skipping KanjiVG (e.g. offline).
        #[arg(long)]
        no_parts: bool,
    },
    /// Download examples.utf.gz from EDRDG and decompress it.
    DownloadExamples {
        #[arg(short, long)]
        output_dir: Option<PathBuf>,
    },
    /// Build the examples binary index from examples.utf.
    BuildExamples {
        #[arg(short, long)]
        input: PathBuf,
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// JMdict_e XML; downloaded if omitted.
        #[arg(short, long)]
        jmdict: Option<PathBuf>,
    },
    /// Compile data/grammar.toml into the grammar dictionary.
    BuildGrammar {
        /// Output path (default: extension/data/grammar.bin)
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Write data/jlpt-words.tsv, the JLPT word list the app embeds, from
    /// Waller's lists, ordered by use in Tatoeba (examples.utf, downloaded
    /// if missing) and the JMdict index's frequency tags.
    BuildJlpt {
        /// JMdict index (default: extension/data/jmdict.bin)
        #[arg(long)]
        jmdict: Option<PathBuf>,
    },
    /// Speak every grammar example with a running VOICEVOX engine into
    /// Opus files, named as grammar.bin names them; makes only the missing
    /// files. The server serves <data dir>/audio/grammar at /api/grammar-audio.
    GrammarAudio {
        /// Output directory (default: audio/grammar)
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(long, default_value = "http://127.0.0.1:50021")]
        engine: String,
        /// Make at most this many files, to try it out; skips the pruning.
        #[arg(long)]
        limit: Option<usize>,
        /// Make nothing: list the examples the engine may misread, in
        /// audio/grammar-check.txt. Fix one with `say = "…"` in grammar.toml.
        #[arg(long)]
        check: bool,
        /// JMdict index for --check (default: extension/data/jmdict.bin)
        #[arg(long)]
        jmdict: Option<PathBuf>,
        /// Tanaka corpus for --check (default: ./examples.utf)
        #[arg(long)]
        examples: Option<PathBuf>,
    },
    /// Build everything: WASM modules + dict index.
    BuildAll {
        /// Path to JMdict_e (uncompressed XML).
        /// If omitted, downloads it automatically first.
        #[arg(short, long)]
        input: Option<PathBuf>,
    },
    /// Build only the binary dict indexes (JMdict, KANJIDIC2, examples,
    /// grammar). Downloads inputs if missing. Used by the
    /// `yomeru-dicts` Docker builder service, which has neither
    /// wasm-pack nor npm available.
    BuildDicts {
        #[arg(short, long)]
        input: Option<PathBuf>,
    },
    /// Everything `build-all` builds except the dict indexes: the release
    /// workflow builds those once in their own job and hands them over.
    BuildExtension,
    /// Build the extension TypeScript/Svelte sources via npm.
    BuildJs,
    /// Package the extension into release/ and japanese-reader.zip.
    Package,
    /// Download the corpora the `--ignored` tests measure on: examples.utf
    /// and the typo dataset, jwtd-test.jsonl.
    Prepare,
    /// Run `cargo test` for host crates only (not WASM).
    Test,
    /// Isolated test setup: a dev-mode yomeru-server on its own database plus
    /// Firefox on the throwaway `extension/dev-profile`, already signed in to
    /// that server, so testing never touches your real cards, login or sync
    /// server. Stops the server when Firefox closes. Run `cargo xtask build` /
    /// `build-js` first for fresh code.
    Dev {
        /// Port for the dev server.
        #[arg(long, default_value_t = 8081)]
        port: u16,
        /// SQLite file for the dev server (default: ./yomeru-dev.db).
        #[arg(long)]
        db: Option<PathBuf>,
    },
}

fn main() -> Result<()> {
    // Every ureq agent (downloads, VOICEVOX) uses rustls' process default:
    // ring, as the app does, so no aws-lc C build. ring has no post-quantum
    // key exchange, hence rustls' deprecation; downloads don't need it.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let args = Args::parse();
    let root = project_root()?;

    match args.cmd {
        Cmd::Build { profile } => {
            build_wasm(&root, "jmdict-wasm", &profile)?;
            build_wasm(&root, "srs-wasm", &profile)?;
            build_wasm(&root, "kanjidic-wasm", &profile)?;
            build_wasm(&root, "grammar-wasm", &profile)?;
            build_extension_wasm(&root, &profile)?;
            copy_overlays(&root)?;
            build_grammar(&root, &root.join("extension/data/grammar.bin"))?;
        }

        Cmd::BuildGrammar { output } => {
            let output = output.unwrap_or_else(|| root.join("extension/data/grammar.bin"));
            build_grammar(&root, &output)?;
        }

        Cmd::BuildJlpt { jmdict } => {
            let jmdict = jmdict.unwrap_or_else(|| root.join("extension/data/jmdict.bin"));
            let examples = download_examples(&root)?;
            jlpt::build(&jmdict, &examples, &root.join("data/jlpt-words.tsv"))?;
        }

        Cmd::GrammarAudio {
            output,
            engine,
            limit,
            check,
            jmdict,
            examples,
        } => {
            let output = output.unwrap_or_else(|| root.join("audio/grammar"));
            let jmdict = jmdict.unwrap_or_else(|| root.join("extension/data/jmdict.bin"));
            let examples = examples.unwrap_or_else(|| root.join("examples.utf"));
            let report = root.join("audio/grammar-check.txt");
            let cache = root.join("audio/voicevox-readings.tsv");
            let mode = if check {
                grammar_audio::Mode::Check(grammar_audio::check::Paths {
                    jmdict: &jmdict,
                    examples: &examples,
                    report: &report,
                    cache: &cache,
                })
            } else {
                grammar_audio::Mode::Make {
                    out_dir: &output,
                    limit,
                }
            };
            grammar_audio::run(&root, &engine, mode)?;
        }

        Cmd::DownloadDict { output_dir } => {
            let dir = output_dir.unwrap_or_else(|| root.clone());
            let out = download_jmdict(&dir)?;
            eprintln!("JMdict ready at {}", out.display());
        }

        Cmd::BuildDict { input, output } => {
            let output = output.unwrap_or_else(|| root.join("extension/data/jmdict.bin"));
            build_dict(&root, &input, &output)?;
        }

        Cmd::DownloadKanjidic { output_dir } => {
            let dir = output_dir.unwrap_or_else(|| root.clone());
            let out = download_kanjidic(&dir)?;
            eprintln!("KANJIDIC2 ready at {}", out.display());
        }

        Cmd::BuildKanjidic {
            input,
            output,
            kanjivg,
            no_parts,
        } => {
            let output = output.unwrap_or_else(|| root.join("extension/data/kanjidic.bin"));
            let kanjivg = match kanjivg {
                Some(p) => Some(p),
                None if no_parts => None,
                None => Some(download_kanjivg(&root)?),
            };
            build_kanjidic(&root, &input, kanjivg.as_deref(), &output)?;
            copy_overlays(&root)?;
        }

        Cmd::DownloadExamples { output_dir } => {
            let dir = output_dir.unwrap_or_else(|| root.clone());
            let out = download_examples(&dir)?;
            eprintln!("examples.utf ready at {}", out.display());
        }

        Cmd::BuildExamples {
            input,
            output,
            jmdict,
        } => {
            let output = output.unwrap_or_else(|| root.join("extension/data/examples.bin"));
            let jmdict = match jmdict {
                Some(p) => p,
                None => download_jmdict(&root)?,
            };
            build_examples(&root, &input, &jmdict, &output)?;
        }

        Cmd::BuildAll { input } => {
            build_dicts(&root, input)?;
            build_extension(&root)?;
        }

        Cmd::BuildExtension => {
            build_extension(&root)?;
        }

        Cmd::BuildDicts { input } => {
            build_dicts(&root, input)?;
        }

        Cmd::BuildJs => {
            build_js(&root)?;
        }

        Cmd::Package => {
            package(&root)?;
        }

        Cmd::Dev { port, db } => {
            let db = db.unwrap_or_else(|| root.join("yomeru-dev.db"));
            dev(&root, port, &db)?;
        }

        Cmd::Prepare => {
            for out in [download_examples(&root)?, typos::download(&root)?] {
                eprintln!("{} ready", out.display());
            }
        }

        Cmd::Test => {
            run(Command::new("cargo")
                .args([
                    "test",
                    "--workspace",
                    "--exclude",
                    "jmdict-wasm",
                    "--exclude",
                    "srs-wasm",
                    "--exclude",
                    "kanjidic-wasm",
                    "--exclude",
                    "examples-wasm",
                    "--exclude",
                    "grammar-wasm",
                    "--exclude",
                    "yomeru-android",
                    "--exclude",
                    "yomeru-extension",
                ])
                .current_dir(&root))?;

            // The `full` feature gates real code paths (re_restr handling and
            // the disambiguation table that depends on it) which the default
            // build compiles out entirely, so a default-only run reports green
            // without ever touching them.
            run(Command::new("cargo")
                .args(["test", "-p", "jmdict-build", "--features", "full"])
                .current_dir(&root))?;
        }
    }

    Ok(())
}

/// Downloads JMdict_e.gz from EDRDG, decompresses it, returns the path to the XML file.
fn download_jmdict(dir: &Path) -> Result<PathBuf> {
    download_source(dir, "JMDICT")
}

/// Fetch a gzipped upstream input named by the `<NAME>_URL` /
/// `<NAME>_OUT` keys in `dict-sources.env`, falling back to the optional
/// `<NAME>_FALLBACK_URL`. Skips the network call
/// if the decompressed file already exists at `<dir>/<OUT>`.
fn download_source(dir: &Path, name: &str) -> Result<PathBuf> {
    use flate2::read::GzDecoder;
    use std::io::{Read, Write};

    let primary_url = source(&format!("{name}_URL"))?;
    let urls: Vec<&str> = std::iter::once(primary_url)
        .chain(source_opt(&format!("{name}_FALLBACK_URL")))
        .collect();
    let out_name = source(&format!("{name}_OUT"))?;

    std::fs::create_dir_all(dir)?;
    let out_path = dir.join(out_name);

    if let Ok(meta) = std::fs::metadata(&out_path) {
        if meta.len() > 100_000 {
            eprintln!(
                "{} already exists ({:.1} MB), skipping download.",
                out_path.display(),
                meta.len() as f64 / 1_048_576.0
            );
            return Ok(out_path);
        }
    }

    eprintln!("Downloading {primary_url} ...");
    let gz_bytes = fetch_with_retry(&urls)?;

    eprintln!(
        "Downloaded {:.1} MB compressed.",
        gz_bytes.len() as f64 / 1_048_576.0
    );

    let mut decoder = GzDecoder::new(gz_bytes.as_slice());
    let mut decompressed: Vec<u8> = Vec::new();
    decoder
        .read_to_end(&mut decompressed)
        .with_context(|| format!("Failed to decompress {name}"))?;

    std::fs::File::create(&out_path)
        .and_then(|mut f| f.write_all(&decompressed))
        .with_context(|| format!("Failed to write {}", out_path.display()))?;

    eprintln!(
        "Decompressed to {} ({:.1} MB).",
        out_path.display(),
        decompressed.len() as f64 / 1_048_576.0
    );

    Ok(out_path)
}

/// Delays before each retry of a failed download. EDRDG occasionally times
/// out from CI runners; a connection that fails once usually works seconds
/// later, so a few spaced attempts beat failing the whole release.
const DOWNLOAD_RETRY_DELAYS: [u64; 3] = [5, 15, 45];

/// GETs the first of `urls` that answers and reads the whole body, retrying
/// on any failure: connect, HTTP error status, or a body cut off mid-read.
/// Each attempt tries every URL in order before waiting. Explicit timeouts
/// make a stalled connection fail (and get retried) instead of hanging the
/// build.
fn fetch_with_retry(urls: &[&str]) -> Result<Vec<u8>> {
    use std::io::Read;
    use std::time::Duration;

    // ureq 3's body timeout is a total budget, not a per-read one as in
    // ureq 2: give the whole download room for a slow mirror.
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(120)))
        .timeout_recv_body(Some(Duration::from_secs(15 * 60)))
        .build()
        .into();
    let get = |url: &str| -> Result<Vec<u8>> {
        let response = agent
            .get(url)
            .call()
            .with_context(|| format!("Failed to GET {url}"))?;
        let mut body = Vec::new();
        response
            .into_body()
            .into_reader()
            .read_to_end(&mut body)
            .with_context(|| format!("Failed to read response body from {url}"))?;
        Ok(body)
    };
    let attempt = || -> Result<Vec<u8>> {
        let mut last = None;
        for (i, url) in urls.iter().enumerate() {
            if i > 0 {
                eprintln!("Trying fallback {url} ...");
            }
            match get(url) {
                Ok(body) => return Ok(body),
                Err(e) => {
                    if i + 1 < urls.len() {
                        eprintln!("{e:#}");
                    }
                    last = Some(e);
                }
            }
        }
        Err(last.unwrap_or_else(|| anyhow!("no URL to fetch")))
    };

    let mut delays = DOWNLOAD_RETRY_DELAYS.iter();
    loop {
        match attempt() {
            Ok(body) => return Ok(body),
            Err(e) => match delays.next() {
                Some(&secs) => {
                    eprintln!("{e:#}\nRetrying in {secs} s...");
                    std::thread::sleep(Duration::from_secs(secs));
                }
                None => {
                    return Err(e.context(format!(
                        "giving up after {} attempts",
                        DOWNLOAD_RETRY_DELAYS.len() + 1
                    )));
                }
            },
        }
    }
}

fn package(root: &Path) -> Result<()> {
    use zip::write::SimpleFileOptions;
    use zip::CompressionMethod;

    let ext = root.join("extension");
    let release = root.join("release");

    if release.exists() {
        std::fs::remove_dir_all(&release)?;
    }
    std::fs::create_dir_all(&release)?;

    // Static files required by the manifest.
    let static_files = [
        "manifest.json",
        "options.html",
        "options-dx-loader.js",
        "_generated/jmdict-wasm/jmdict_wasm.js",
        "_generated/jmdict-wasm/jmdict_wasm_bg.wasm",
        "_generated/srs-wasm/srs_wasm.js",
        "_generated/srs-wasm/srs_wasm_bg.wasm",
        "_generated/kanjidic-wasm/kanjidic_wasm.js",
        "_generated/kanjidic-wasm/kanjidic_wasm_bg.wasm",
        "data/jmdict.bin",
        "data/kanjidic.bin",
        "_generated/examples-wasm/examples_wasm.js",
        "_generated/examples-wasm/examples_wasm_bg.wasm",
        "data/examples.bin",
        "data/grammar.bin",
        "_generated/grammar-wasm/grammar_wasm.js",
        "_generated/grammar-wasm/grammar_wasm_bg.wasm",
        "_generated/yomeru-extension/yomeru_extension.js",
        "_generated/yomeru-extension/yomeru_extension_bg.wasm",
    ];

    for rel in &static_files {
        let src = ext.join(rel);
        if !src.exists() {
            bail!(
                "Missing required file: {} — run build-all first",
                src.display()
            );
        }
        let dest = release.join(rel);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(&src, &dest)?;
        eprintln!("  {rel}");
    }

    // Optional: copied straight from the source so a stale
    // `extension/data` copy can't ship.
    for name in OVERLAY_FILES {
        let src = root.join("data").join(name);
        if src.exists() {
            std::fs::copy(&src, release.join("data").join(name))?;
            eprintln!("  data/{name}");
        }
    }

    // The Dioxus app's wasm-bindgen JS statically imports inline snippets from
    // a `snippets/` subdir (one per crate that uses `inline_js`/`eval`). Without
    // them the ESM module fails to load and the options page hangs on "Loading…"
    // — even though it works under `web-ext run`, where the snippets live in the
    // source tree. Copy the whole tree.
    let snippets_src = ext.join("_generated/yomeru-extension/snippets");
    if snippets_src.exists() {
        copy_dir(
            &snippets_src,
            &release.join("_generated/yomeru-extension/snippets"),
        )?;
        eprintln!("  _generated/yomeru-extension/snippets/");
    } else {
        bail!(
            "Missing required dir: {} — run build-all first",
            snippets_src.display()
        );
    }

    // Icons are optional (may not exist during development).
    let icons_src = ext.join("icons");
    if icons_src.exists() {
        copy_dir(&icons_src, &release.join("icons"))?;
        eprintln!("  icons/");
    }

    // Copy the entire dist/ tree (content.js, background.js, options.js + any chunks).
    let dist_src = ext.join("dist");
    if !dist_src.exists() {
        bail!("extension/dist/ not found — run build-js first");
    }
    copy_dir(&dist_src, &release.join("dist"))?;
    eprintln!("  dist/  ({} files)", count_files(&release.join("dist")));

    // Create the zip.
    let zip_path = root.join("yomeru.zip");
    let zip_file = std::fs::File::create(&zip_path)?;
    let mut zip = zip::ZipWriter::new(zip_file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip_add_dir(&release, &release, &mut zip, opts)?;
    zip.finish()?;

    eprintln!("\nRelease directory : {}", release.display());
    eprintln!("Release zip       : {}", zip_path.display());
    Ok(())
}

fn copy_dir(src: &Path, dest: &Path) -> Result<()> {
    std::fs::create_dir_all(dest)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let dest_path = dest.join(entry.file_name());
        if ty.is_file() {
            std::fs::copy(entry.path(), dest_path)?;
        } else if ty.is_dir() {
            copy_dir(&entry.path(), &dest_path)?;
        }
    }
    Ok(())
}

fn count_files(dir: &Path) -> usize {
    std::fs::read_dir(dir).map_or(0, |rd| {
        rd.filter_map(|e| e.ok())
            .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
            .count()
    })
}

fn zip_add_dir(
    dir: &Path,
    base: &Path,
    zip: &mut zip::ZipWriter<std::fs::File>,
    opts: zip::write::SimpleFileOptions,
) -> Result<()> {
    use std::io::Write;
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let rel = path
            .strip_prefix(base)?
            .to_str()
            .with_context(|| format!("non-UTF-8 path {}", path.display()))?
            .replace('\\', "/");
        if path.is_file() {
            zip.start_file(&rel, opts)?;
            zip.write_all(&std::fs::read(&path)?)?;
        } else if path.is_dir() {
            zip_add_dir(&path, base, zip, opts)?;
        }
    }
    Ok(())
}

/// Account the dev build signs in with (dev mode accepts any address).
const DEV_EMAIL: &str = "dev@yomeru.local";

/// Runs the dev server and a web-ext Firefox side by side; see `Cmd::Dev`.
fn dev(root: &Path, port: u16, db: &Path) -> Result<()> {
    use std::net::TcpStream;
    use std::time::{Duration, Instant};

    // Resolve npx before starting anything, so a shell without Node on PATH
    // (e.g. nvm not activated in this terminal) fails up front with a clear
    // message instead of after the server is already running.
    let npx = find_tool("npx").context(
        "npx not found on PATH — activate Node in this shell (e.g. `nvm use`) and retry",
    )?;

    run(Command::new("cargo")
        .args(["build", "-p", "server"])
        .current_dir(root))?;

    // Spawn the binary itself rather than `cargo run`, so killing it below
    // actually stops the server instead of orphaning it under a dead cargo.
    // Every setting is passed as a flag: flags win over the env vars that
    // server/.env may hold (real DB path, SMTP), and --dev-mode also binds
    // to loopback only and logs in any email without an OTP.
    let server_bin = root.join("target/debug/yomeru-server");
    let mut server = Command::new(&server_bin)
        .args(["--dev-mode", "--port", &port.to_string(), "--db"])
        .arg(db)
        .arg("--data-dir")
        .arg(root.join("extension/data"))
        .current_dir(root)
        .spawn()
        .with_context(|| format!("start {}", server_bin.display()))?;

    let addr = format!("127.0.0.1:{port}");
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(status) = server.try_wait()? {
            bail!("dev server exited before listening ({status})");
        }
        if TcpStream::connect(&addr).is_ok() {
            break;
        }
        if Instant::now() > deadline {
            let _ = server.kill();
            bail!("dev server not listening on {addr} after 60s");
        }
        std::thread::sleep(Duration::from_millis(200));
    }

    // Read by the dev build's background script (src/background/dev-config.ts)
    // to point itself at this server and sign in. Not in `package`'s file
    // list, and deleted again below once Firefox closes.
    let dev_config = root.join("extension/dev-config.json");
    let server_url = format!("http://{addr}");
    std::fs::write(
        &dev_config,
        format!("{{\n  \"serverUrl\": \"{server_url}\",\n  \"email\": \"{DEV_EMAIL}\"\n}}\n"),
    )
    .with_context(|| format!("write {}", dev_config.display()))?;

    eprintln!();
    eprintln!("Dev server: {server_url}  (db: {})", db.display());
    eprintln!("A fresh dev profile signs in to it automatically as {DEV_EMAIL}.");
    eprintln!("The profile is kept in extension/dev-profile between runs; it never");
    eprintln!("overwrites a server URL already set there (delete the profile to reset).");
    eprintln!();

    // web-ext picks up extension/web-ext-config.cjs (the dev-profile setup)
    // and reloads the extension when files in extension/ change.
    let firefox = Command::new(&npx)
        .args(["--yes", "web-ext", "run"])
        .current_dir(root.join("extension"))
        .status();

    let _ = server.kill();
    let _ = server.wait();
    let _ = std::fs::remove_file(&dev_config);
    let status = firefox.with_context(|| format!("run {} web-ext run", npx.display()))?;
    if !status.success() {
        bail!("web-ext exited with {status}");
    }
    Ok(())
}

/// Absolute path of `name` as found on PATH, if any.
fn find_tool(name: &str) -> Option<PathBuf> {
    let out = Command::new("which").arg(name).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let p = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    p.exists().then_some(p)
}

fn find_npm() -> Result<PathBuf> {
    find_tool("npm").context("npm not found — make sure Node.js is installed and npm is on PATH")
}

fn build_js(root: &Path) -> Result<()> {
    let npm = find_npm()?;
    let ext_dir = root.join("extension");
    if !ext_dir.join("node_modules").exists() {
        eprintln!("Running npm install in extension/...");
        run(Command::new(&npm).args(["install"]).current_dir(&ext_dir))?;
    }
    run(Command::new(&npm)
        .args(["run", "build"])
        .current_dir(&ext_dir))?;
    eprintln!("Built extension JS/Svelte → extension/{{content,background,options}}/");
    Ok(())
}

fn build_extension_wasm(root: &Path, profile: &str) -> Result<()> {
    let out_dir = root.join("extension/_generated/yomeru-extension");
    let crate_dir = root.join("app/extension");
    let profile_flag = if profile == "release" {
        "--release"
    } else {
        "--dev"
    };
    run(Command::new("wasm-pack")
        .arg("build")
        .arg(&crate_dir)
        .args(["--target", "web", "--out-dir"])
        .arg(&out_dir)
        .arg(profile_flag)
        .current_dir(root))?;
    eprintln!("Built yomeru-extension → {}", out_dir.display());
    Ok(())
}

fn build_wasm(root: &Path, crate_name: &str, profile: &str) -> Result<()> {
    let out_dir = root.join(format!("extension/_generated/{crate_name}"));
    let crate_dir = root.join(format!("crates/{crate_name}"));

    let profile_flag = if profile == "release" {
        "--release"
    } else {
        "--dev"
    };

    run(Command::new("wasm-pack")
        .arg("build")
        .arg(&crate_dir)
        .args(["--target", "web", "--out-dir"])
        .arg(&out_dir)
        .arg(profile_flag)
        .current_dir(root))?;

    eprintln!("Built {crate_name} → {}", out_dir.display());
    Ok(())
}

fn download_kanjidic(dir: &Path) -> Result<PathBuf> {
    download_source(dir, "KANJIDIC")
}

fn download_kanjivg(dir: &Path) -> Result<PathBuf> {
    download_source(dir, "KANJIVG")
}

/// Build all three binary dict indexes into `extension/data/`.
/// Downloads missing inputs first.
/// The release build of the extension's wasm modules and JS, given the dict
/// indexes are already in `extension/data/`.
fn build_extension(root: &Path) -> Result<()> {
    // From the checked-in TOML, so the release job needn't hand it over.
    build_grammar(root, &root.join("extension/data/grammar.bin"))?;
    build_wasm(root, "jmdict-wasm", "release")?;
    build_wasm(root, "srs-wasm", "release")?;
    build_wasm(root, "kanjidic-wasm", "release")?;
    build_wasm(root, "examples-wasm", "release")?;
    build_wasm(root, "grammar-wasm", "release")?;
    build_extension_wasm(root, "release")?;
    build_js(root)
}

fn build_dicts(root: &Path, input: Option<PathBuf>) -> Result<()> {
    let xml_path = match input {
        Some(p) => p,
        None => {
            eprintln!("No --input given, downloading JMdict automatically...");
            download_jmdict(root)?
        }
    };
    build_dict(root, &xml_path, &root.join("extension/data/jmdict.bin"))?;
    eprintln!("Downloading KANJIDIC2...");
    let kanjidic_xml = download_kanjidic(root)?;
    eprintln!("Downloading KanjiVG...");
    let kanjivg_xml = download_kanjivg(root)?;
    build_kanjidic(
        root,
        &kanjidic_xml,
        Some(&kanjivg_xml),
        &root.join("extension/data/kanjidic.bin"),
    )?;
    eprintln!("Downloading example sentences...");
    let examples_utf = download_examples(root)?;
    build_examples(
        root,
        &examples_utf,
        &xml_path,
        &root.join("extension/data/examples.bin"),
    )?;
    copy_overlays(root)?;
    build_grammar(root, &root.join("extension/data/grammar.bin"))?;
    Ok(())
}

/// Compiles the checked-in `data/grammar.toml` into `output`.
fn build_grammar(root: &Path, output: &Path) -> Result<()> {
    let src = root.join("data/grammar.toml");
    let text =
        std::fs::read_to_string(&src).with_context(|| format!("reading {}", src.display()))?;
    let compiled = grammar_core::compile(&text).context("compiling data/grammar.toml")?;
    for w in &compiled.warnings {
        eprintln!("  warning: {w}");
    }
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(output, &compiled.bytes)
        .with_context(|| format!("writing {}", output.display()))?;
    eprintln!(
        "Built {} grammar points → {} ({} KB)",
        compiled.entries,
        output.display(),
        compiled.bytes.len() / 1024
    );
    Ok(())
}

/// Checked-in files laid over KANJIDIC at lookup time: mnemonics and plain
/// part names. No build step, and each is optional.
const OVERLAY_FILES: [&str; 2] = ["kanji-mnemonics.tsv", "part-names.tsv"];

/// Copy the overlay files from `data/` next to the dictionaries in
/// `extension/data/`.
fn copy_overlays(root: &Path) -> Result<()> {
    let dest_dir = root.join("extension/data");
    std::fs::create_dir_all(&dest_dir)?;
    for name in OVERLAY_FILES {
        let src = root.join("data").join(name);
        if !src.exists() {
            eprintln!("No data/{name}; kanji go without it.");
            continue;
        }
        let dest = dest_dir.join(name);
        std::fs::copy(&src, &dest)?;
        eprintln!("Copied data/{name} to {}", dest.display());
    }
    Ok(())
}

fn download_examples(dir: &Path) -> Result<PathBuf> {
    download_source(dir, "EXAMPLES")
}

fn build_examples(root: &Path, input: &Path, jmdict: &Path, output: &Path) -> Result<()> {
    run(Command::new("cargo")
        .args([
            "run",
            "--package",
            "examples-build",
            "--release",
            "--",
            "--input",
        ])
        .arg(input)
        .arg("--jmdict")
        .arg(jmdict)
        .arg("--output")
        .arg(output)
        .current_dir(root))?;
    Ok(())
}

fn build_kanjidic(root: &Path, input: &Path, kanjivg: Option<&Path>, output: &Path) -> Result<()> {
    let mut cmd = Command::new("cargo");
    cmd.args([
        "run",
        "--package",
        "kanjidic-build",
        "--release",
        "--",
        "--input",
    ])
    .arg(input)
    .arg("--output")
    .arg(output)
    .arg("--groups-out")
    .arg(root.join("data/kanji-groups.tsv"))
    .arg("--frequency")
    .arg(root.join("data/kanji-frequency-wikipedia.csv"))
    .arg("--examples")
    .arg(download_examples(root)?);
    if let Some(kanjivg) = kanjivg {
        cmd.arg("--kanjivg").arg(kanjivg);
    }
    run(cmd.current_dir(root))?;
    Ok(())
}

/// Builds the JMdict index.
fn build_dict(root: &Path, input: &Path, output: &Path) -> Result<()> {
    run(Command::new("cargo")
        .args([
            "run",
            "--package",
            "jmdict-build",
            "--release",
            "--",
            "--input",
        ])
        .arg(input)
        .arg("--output")
        .arg(output)
        .current_dir(root))?;
    Ok(())
}

/// `cmd` without what `cargo run` tells xtask of its own package. `ring`'s
/// build script watches those variables: a cargo started with them builds it
/// and all above it (rustls, the server) again, and so does the next `cargo
/// xtask`, without them.
fn without_own_env(cmd: &mut Command) -> &mut Command {
    for (name, _) in std::env::vars_os() {
        let own = name
            .to_str()
            .is_some_and(|n| n.starts_with("CARGO_PKG_") || n.starts_with("CARGO_MANIFEST_"));
        if own {
            cmd.env_remove(name);
        }
    }
    cmd
}

fn run(cmd: &mut Command) -> Result<()> {
    let status = without_own_env(cmd).status()?;
    if !status.success() {
        bail!("Command failed: {:?}", cmd);
    }
    Ok(())
}

fn project_root() -> Result<PathBuf> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_owned)
        .context("xtask should be inside the workspace")
}
