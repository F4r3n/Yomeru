use anyhow::{Result, bail};

use crate::client_ip::TrustProxy;

pub struct Config {
    pub port: u16,
    /// Address to listen on. Defaults to `0.0.0.0`, but to `127.0.0.1` in dev
    /// mode — dev mode hands out session tokens without any verification, so it
    /// must not be reachable off-box by accident. Override with `YOMERU_BIND`
    /// (needed to reach a dev server from a phone on the LAN).
    pub bind: String,
    pub db_path: String,
    pub data_dir: String,
    /// `grammar.bin` and the kanji overlays (built from the repo's `data/`).
    /// `YOMERU_BUNDLED_DIR`, default `data_dir`; the image sets its own copy.
    pub bundled_dir: String,
    /// The grammar example audio (`cargo xtask grammar-audio`), served at
    /// `/api/grammar-audio`. `YOMERU_AUDIO_DIR`, default
    /// `<data_dir>/audio/grammar`.
    pub audio_dir: String,
    /// Which peers may set the client address via forwarding headers.
    /// `YOMERU_TRUST_PROXY` = `none` | `private` (default) | `all`.
    pub trust_proxy: TrustProxy,
    /// Number of trusted proxies in front of the server. Used to index
    /// `X-Forwarded-For` from the right. `YOMERU_TRUSTED_PROXY_HOPS`, default 1.
    pub proxy_hops: usize,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub smtp_from: String,
    pub smtp_user: Option<String>,
    pub smtp_pass: Option<String>,
    /// Dev mode: skip SMTP (print OTP to stdout) and skip Bearer-token
    /// check on /api/sync. Toggle with `YOMERU_DEV_MODE=1` or `--dev-mode`.
    pub dev_mode: bool,
    /// Skip all rate limiting, for load testing. Only honored in dev mode.
    /// `YOMERU_NO_RATE_LIMIT=1` or `--no-rate-limit`.
    pub no_rate_limit: bool,
    /// Who runs this server, as shown on the privacy page (the GDPR "data
    /// controller"): a name, or a name and postal address. Unset → the page
    /// says the operator hasn't filled it in. `YOMERU_PRIVACY_CONTROLLER`.
    pub privacy_controller: Option<String>,
    /// Where users send data requests (access, deletion…), shown on the
    /// privacy page. `YOMERU_PRIVACY_CONTACT`.
    pub privacy_contact: Option<String>,
}

impl Config {
    pub fn from_args() -> Result<Self> {
        let args: Vec<String> = std::env::args().collect();

        fn cli_flag(args: &[String], name: &str) -> Option<String> {
            args.windows(2)
                .find(|w| w.first().map(String::as_str) == Some(name))
                .and_then(|w| w.get(1).cloned())
        }

        // CLI flag wins; env var is the fallback. Empty strings are treated as unset.
        fn resolve(args: &[String], cli: &str, env: &str) -> Option<String> {
            cli_flag(args, cli)
                .or_else(|| std::env::var(env).ok())
                .filter(|s| !s.is_empty())
        }

        let dev_mode = cli_flag(&args, "--dev-mode").is_some()
            || matches!(
                std::env::var("YOMERU_DEV_MODE").as_deref(),
                Ok("1" | "true" | "TRUE" | "yes")
            );

        let no_rate_limit = dev_mode
            && (args.iter().any(|a| a == "--no-rate-limit")
                || matches!(
                    std::env::var("YOMERU_NO_RATE_LIMIT").as_deref(),
                    Ok("1" | "true" | "TRUE" | "yes")
                ));

        // SMTP is only required when dev_mode is off — in dev we short-circuit
        // OTP delivery and never reach lettre.
        let smtp_host = resolve(&args, "--smtp-host", "YOMERU_SMTP_HOST");
        let smtp_from = resolve(&args, "--smtp-from", "YOMERU_SMTP_FROM");
        if !dev_mode {
            if smtp_host.is_none() {
                bail!("smtp host required (--smtp-host or YOMERU_SMTP_HOST)");
            }
            if smtp_from.is_none() {
                bail!("smtp from required (--smtp-from or YOMERU_SMTP_FROM)");
            }
        }

        // Unparseable values are a misconfiguration that would silently weaken
        // (or break) rate limiting, so fail loudly rather than guessing.
        let trust_proxy = match resolve(&args, "--trust-proxy", "YOMERU_TRUST_PROXY") {
            Some(s) => match TrustProxy::parse(&s) {
                Some(t) => t,
                None => bail!("invalid trust-proxy {s:?} (expected none, private, or all)"),
            },
            None => TrustProxy::Private,
        };
        let proxy_hops = match resolve(&args, "--proxy-hops", "YOMERU_TRUSTED_PROXY_HOPS") {
            Some(s) => match s.parse::<usize>() {
                Ok(n) if n >= 1 => n,
                _ => bail!("invalid proxy-hops {s:?} (expected a positive integer)"),
            },
            None => 1,
        };

        // Dev mode issues session tokens for any address with no OTP, so the
        // safe default there is loopback-only: a stray YOMERU_DEV_MODE=1 in a
        // deployed environment then fails closed instead of exposing an open
        // door. An explicit --bind/YOMERU_BIND still wins, so LAN testing
        // against a phone stays possible — it just has to be deliberate.
        let bind = resolve(&args, "--bind", "YOMERU_BIND").unwrap_or_else(|| {
            if dev_mode {
                "127.0.0.1".into()
            } else {
                "0.0.0.0".into()
            }
        });

        let data_dir =
            resolve(&args, "--data-dir", "YOMERU_DATA_DIR").unwrap_or_else(|| "./data".into());
        Ok(Self {
            bind,
            port: resolve(&args, "--port", "YOMERU_PORT")
                .and_then(|s| s.parse().ok())
                .unwrap_or(8080),
            db_path: resolve(&args, "--db", "YOMERU_DB_PATH")
                .unwrap_or_else(|| "./yomeru.db".into()),
            audio_dir: resolve(&args, "--audio-dir", "YOMERU_AUDIO_DIR")
                .unwrap_or_else(|| format!("{data_dir}/audio/grammar")),
            bundled_dir: resolve(&args, "--bundled-dir", "YOMERU_BUNDLED_DIR")
                .unwrap_or_else(|| data_dir.clone()),
            data_dir,
            trust_proxy,
            proxy_hops,
            smtp_host: smtp_host.unwrap_or_default(),
            smtp_port: resolve(&args, "--smtp-port", "YOMERU_SMTP_PORT")
                .and_then(|s| s.parse().ok())
                .unwrap_or(587),
            smtp_from: smtp_from.unwrap_or_default(),
            smtp_user: resolve(&args, "--smtp-user", "YOMERU_SMTP_USER"),
            smtp_pass: resolve(&args, "--smtp-pass", "YOMERU_SMTP_PASS"),
            dev_mode,
            no_rate_limit,
            privacy_controller: resolve(&args, "--privacy-controller", "YOMERU_PRIVACY_CONTROLLER"),
            privacy_contact: resolve(&args, "--privacy-contact", "YOMERU_PRIVACY_CONTACT"),
        })
    }
}
