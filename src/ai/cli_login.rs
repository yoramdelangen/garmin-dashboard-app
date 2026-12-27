//! Sign-in for the command-line AI tools (Claude Code: `claude auth login`, Codex: `codex login --device-auth`).
//! The tool is started once inside a pseudo-terminal and kept alive in memory while the person approves the
//! sign-in in their own browser (so it works in a headless container). We only extract the sign-in URL (and for
//! Codex the one-time device code) from its output and optionally forward the code the person pastes back (Claude).
//! The tools store their own credentials under $HOME (/data/app/home in Docker). Nothing from the output is
//! logged, and only fixed commands are ever run.
use anyhow::{bail, Result};
use std::{
    process::Stdio,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::{ChildStdin, Command},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Claude,
    Codex,
}

impl Kind {
    pub fn parse(s: &str) -> Option<Kind> {
        match s {
            "claude_cli" => Some(Kind::Claude),
            "codex_cli" => Some(Kind::Codex),
            _ => None,
        }
    }
    pub fn key(self) -> &'static str {
        match self { Kind::Claude => "claude_cli", Kind::Codex => "codex_cli" }
    }
    pub fn label(self) -> &'static str {
        match self { Kind::Claude => "Claude Code", Kind::Codex => "Codex" }
    }
    /// Arguments that print the sign-in URL and wait for it to be completed.
    fn login_args(self) -> &'static [&'static str] {
        match self { Kind::Claude => &["auth", "login"], Kind::Codex => &["login", "--device-auth"] }
    }
    fn status_args(self) -> &'static [&'static str] {
        match self { Kind::Claude => &["auth", "status"], Kind::Codex => &["login", "status"] }
    }
    /// Claude shows the code on a web page that has to be pasted back; Codex polls by itself.
    pub fn needs_code(self) -> bool {
        self == Kind::Claude
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Starting,
    Waiting,
    Done,
    Failed,
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub kind: Kind,
    pub phase: Phase,
    pub url: Option<String>,
    pub device_code: Option<String>,
    pub error: Option<String>,
}

struct Active {
    snap: Snapshot,
    stdin: Option<ChildStdin>,
    started: Instant,
    task: Option<tokio::task::JoinHandle<()>>,
}

#[derive(Default, Clone)]
pub struct Login(Arc<Mutex<Option<Active>>>);

const MAX_LOGIN: Duration = Duration::from_secs(600);

fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            match it.peek() {
                Some('[') => { it.next(); while let Some(n) = it.next() { if ('@'..='~').contains(&n) { break; } } }
                Some(']') => { it.next(); while let Some(n) = it.next() { if n == '\u{7}' || n == '\u{1b}' { break; } } }
                _ => { it.next(); }
            }
        } else if c != '\r' {
            out.push(c);
        }
    }
    out
}

/// First https URL in the text (the sign-in page).
pub fn find_url(text: &str) -> Option<String> {
    let i = text.find("https://")?;
    let url: String = text[i..].chars().take_while(|c| !c.is_whitespace() && !c.is_control() && *c != '"' && *c != '\'' && *c != '>').collect();
    (url.len() > 12).then_some(url)
}

/// Codex device code, like `ABCD-12345`.
pub fn find_device_code(text: &str) -> Option<String> {
    for w in text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')) {
        let mut p = w.split('-');
        if let (Some(a), Some(b), None) = (p.next(), p.next(), p.next()) {
            let ok = |s: &str, n: std::ops::RangeInclusive<usize>| n.contains(&s.len()) && s.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
            if ok(a, 4..=6) && ok(b, 4..=6) && w.chars().any(|c| c.is_ascii_digit() || c.is_ascii_uppercase()) {
                return Some(w.to_string());
            }
        }
    }
    None
}

fn code_ok(c: &str) -> bool {
    !c.is_empty() && c.len() <= 400 && c.chars().all(|c| c.is_ascii_alphanumeric() || "#_-~.=+/:".contains(c))
}

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

impl Login {
    pub fn snapshot(&self) -> Option<Snapshot> {
        let mut g = self.0.lock().unwrap();
        if let Some(a) = g.as_mut() {
            if a.started.elapsed() > MAX_LOGIN && matches!(a.snap.phase, Phase::Starting | Phase::Waiting) {
                if let Some(t) = &a.task { t.abort(); }
                a.stdin = None;
                a.snap.phase = Phase::Failed;
                a.snap.error = Some("Sign-in took too long. Start again.".into());
            }
        }
        g.as_ref().map(|a| a.snap.clone())
    }

    pub fn clear(&self) {
        if let Some(a) = self.0.lock().unwrap().take() {
            if let Some(t) = a.task { t.abort(); } // kill_on_drop ends the tool
        }
    }

    /// Start `<tool> auth login` in a pseudo-terminal (replaces any sign-in in progress).
    pub fn start(&self, kind: Kind, path: &str) -> Result<()> {
        if path.trim().is_empty() || path.chars().any(|c| c.is_control()) || path.len() > 300 {
            bail!("invalid path");
        }
        self.clear();
        let inner = format!("stty cols 4000 2>/dev/null; exec {} {}", sh_quote(path), kind.login_args().join(" "));
        let mut cmd = Command::new("script");
        if cfg!(target_os = "macos") {
            cmd.args(["-q", "/dev/null", "sh", "-c", &inner]);
        } else {
            cmd.args(["-qefc", &inner, "/dev/null"]);
        }
        // BROWSER=true: the tool must not try to open a browser on the server; the person opens the link themselves.
        cmd.env("BROWSER", "true").env("NO_COLOR", "1").env("TERM", "xterm")
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true);
        let mut child = cmd.spawn().map_err(|e| anyhow::anyhow!("cannot start sign-in ('script' missing?): {e}"))?;
        let stdin = child.stdin.take();
        let mut out = child.stdout.take().ok_or_else(|| anyhow::anyhow!("no output"))?;
        // Register the sign-in before the reader task starts, so the first output can never be missed.
        *self.0.lock().unwrap() = Some(Active {
            snap: Snapshot { kind, phase: Phase::Starting, url: None, device_code: None, error: None },
            stdin,
            started: Instant::now(),
            task: None,
        });
        let me = self.clone();
        let path_owned = path.to_string();
        let task = tokio::spawn(async move {
            let mut text = String::new();
            let mut buf = [0u8; 2048];
            loop {
                match out.read(&mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        text.push_str(&String::from_utf8_lossy(&buf[..n]));
                        if text.len() > 20_000 { let cut = text.len() - 10_000; text = text[text.char_indices().find(|(i, _)| *i >= cut).map(|(i, _)| i).unwrap_or(0)..].to_string(); }
                        let clean = strip_ansi(&text);
                        let mut g = me.0.lock().unwrap();
                        if let Some(a) = g.as_mut() {
                            if a.snap.url.is_none() {
                                if let Some(u) = find_url(&clean) { a.snap.url = Some(u); a.snap.phase = Phase::Waiting; }
                            }
                            if kind == Kind::Codex && a.snap.device_code.is_none() && a.snap.url.is_some() {
                                a.snap.device_code = find_device_code(&clean[clean.find("https://").unwrap_or(0)..]);
                            }
                        }
                    }
                }
            }
            let _ = child.wait().await;
            // Trust the tool's own status check over its exit code.
            let signed = status_of(kind, &path_owned).await.signed_in;
            let mut g = me.0.lock().unwrap();
            if let Some(a) = g.as_mut() {
                a.stdin = None;
                if signed {
                    a.snap.phase = Phase::Done;
                } else {
                    a.snap.phase = Phase::Failed;
                    a.snap.error = Some(if a.snap.url.is_none() { "The tool did not give a sign-in link.".into() } else { "Sign-in did not finish. Start again.".into() });
                }
            }
        });
        if let Some(a) = self.0.lock().unwrap().as_mut() { a.task = Some(task); }

        Ok(())
    }

    /// Forward the code the person copied from the sign-in page (Claude Code).
    pub async fn submit_code(&self, code: &str) -> Result<()> {
        let code = code.trim();
        if !code_ok(code) {
            bail!("that doesn't look like a sign-in code");
        }
        let mut stdin = {
            let mut g = self.0.lock().unwrap();
            let a = g.as_mut().ok_or_else(|| anyhow::anyhow!("no sign-in in progress"))?;
            if !a.snap.kind.needs_code() { bail!("this sign-in finishes by itself"); }
            a.stdin.take().ok_or_else(|| anyhow::anyhow!("sign-in already finished"))?
        };
        let r = async { stdin.write_all(code.as_bytes()).await?; stdin.write_all(b"\r").await?; stdin.flush().await }.await;
        if let Some(a) = self.0.lock().unwrap().as_mut() { a.stdin = Some(stdin); }
        r.map_err(|e| anyhow::anyhow!("could not send the code: {e}"))
    }
}

#[derive(Clone, Debug, Default)]
pub struct ToolStatus {
    pub version: Option<String>,
    pub signed_in: bool,
}

/// Installed? (version) and signed in? Both are quick local checks.
pub async fn status_of(kind: Kind, path: &str) -> ToolStatus {
    async fn run(path: &str, args: &[&str]) -> Option<(bool, String)> {
        let mut c = Command::new(path);
        c.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true);
        let out = tokio::time::timeout(Duration::from_secs(15), c.output()).await.ok()?.ok()?;
        Some((out.status.success(), String::from_utf8_lossy(&out.stdout).trim().to_string()))
    }
    let version = match run(path, &["--version"]).await {
        Some((true, v)) => Some(v.lines().next().unwrap_or("").chars().take(60).collect::<String>()),
        _ => return ToolStatus::default(),
    };
    let signed_in = matches!(run(path, kind.status_args()).await, Some((true, _)));
    ToolStatus { version, signed_in }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_url_and_codes() {
        let t = strip_ansi("\u{1b}[1mOpen\u{1b}[0m https://claude.ai/oauth/authorize?code=true&state=abc \r\nPaste code here if prompted >");
        assert_eq!(find_url(&t).as_deref(), Some("https://claude.ai/oauth/authorize?code=true&state=abc"));
        assert_eq!(find_device_code("Enter this one-time code\n   ABCD-12345\n").as_deref(), Some("ABCD-12345"));
        assert_eq!(find_device_code("sign-in using device-auth now"), None);
        assert!(code_ok("abc123#XyZ_-") && !code_ok("a b") && !code_ok("a;rm") && !code_ok(""));
        assert_eq!(sh_quote("a'b"), "'a'\\''b'");
    }

    fn fake(dir: &std::path::Path, name: &str, body: &str) -> String {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.join(name);
        std::fs::write(&p, body).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p.to_string_lossy().into_owned()
    }

    async fn wait_for(l: &Login, f: impl Fn(&Snapshot) -> bool) -> Snapshot {
        for _ in 0..100 {
            if let Some(s) = l.snapshot() { if f(&s) { return s; } }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("timed out: {:?}", l.snapshot());
    }

    #[tokio::test]
    async fn claude_style_login_url_then_pasted_code() {
        let d = std::env::temp_dir().join(format!("gc-login-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(&d).unwrap();
        let flag = d.join("signed");
        let script = format!("#!/bin/sh\ncase \"$1 $2\" in\n 'auth status') [ -f {f} ] && exit 0 || exit 1;;\n 'auth login') echo 'Open https://example.com/oauth/start?x=1 to sign in'; printf 'Paste code here: '; read code; [ \"$code\" = 'good#code' ] && touch {f} && exit 0; exit 1;;\nesac\nif [ \"$1\" = --version ]; then echo '9.9.9 (fake)'; fi\n", f = flag.display());
        let bin = fake(&d, "claude", &script);
        assert!(!status_of(Kind::Claude, &bin).await.signed_in);
        assert_eq!(status_of(Kind::Claude, &bin).await.version.as_deref(), Some("9.9.9 (fake)"));
        let l = Login::default();
        l.start(Kind::Claude, &bin).unwrap();
        let s = wait_for(&l, |s| s.url.is_some()).await;
        assert_eq!(s.url.as_deref(), Some("https://example.com/oauth/start?x=1"));
        assert!(l.submit_code("bad code!").await.is_err());
        l.submit_code("good#code").await.unwrap();
        let s = wait_for(&l, |s| s.phase == Phase::Done || s.phase == Phase::Failed).await;
        assert_eq!(s.phase, Phase::Done, "{s:?}");
        assert!(status_of(Kind::Claude, &bin).await.signed_in);
        l.clear();
        assert!(l.snapshot().is_none());
    }

    #[tokio::test]
    async fn codex_style_device_login_finishes_by_itself_and_failure_is_reported() {
        let d = std::env::temp_dir().join(format!("gc-login2-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(&d).unwrap();
        let flag = d.join("signed");
        let ok = format!("#!/bin/sh\nif [ \"$1\" = login ] && [ \"$2\" = status ]; then [ -f {f} ] && exit 0 || exit 1; fi\nif [ \"$1\" = login ]; then echo 'Open https://auth.example.com/device and enter'; echo '  WXYZ-98765'; sleep 1; touch {f}; exit 0; fi\n[ \"$1\" = --version ] && echo 'codex-cli 1.0'\n", f = flag.display());
        let bin = fake(&d, "codex", &ok);
        let l = Login::default();
        l.start(Kind::Codex, &bin).unwrap();
        let s = wait_for(&l, |s| s.device_code.is_some()).await;
        assert_eq!((s.url.as_deref(), s.device_code.as_deref()), (Some("https://auth.example.com/device"), Some("WXYZ-98765")));
        assert!(l.submit_code("abc").await.is_err()); // codex needs no pasted code
        assert_eq!(wait_for(&l, |s| s.phase == Phase::Done || s.phase == Phase::Failed).await.phase, Phase::Done);
        // a tool that exits without signing in is reported as failed
        let bad = fake(&d, "bad", "#!/bin/sh\necho 'no link here'; exit 1\n");
        l.start(Kind::Codex, &bad).unwrap();
        let s = wait_for(&l, |s| s.phase == Phase::Failed).await;
        assert!(s.error.is_some());
    }
}
