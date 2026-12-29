//! What to call this build. Releases (optimised builds) show just the version; development builds also show a
//! build number (the commit count), the commit and when they were built.
use chrono::{DateTime, Local};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn is_dev() -> bool {
    cfg!(debug_assertions)
}
pub fn epoch() -> u64 {
    env!("BUILD_EPOCH").parse().unwrap_or(0)
}
/// Build number of a development build, e.g. `#142`; empty for releases or without git.
pub fn number() -> String {
    let n = env!("BUILD_NUMBER");
    if is_dev() && !n.is_empty() { format!("#{n}") } else { String::new() }
}
fn built() -> String {
    DateTime::from_timestamp(epoch() as i64, 0).map(|t| t.with_timezone(&Local).format("%-d %b %H:%M").to_string()).unwrap_or_default()
}
/// One line for the end of a page, e.g. `Version 0.0.4` or `Version 0.0.4 · dev build #142 · built 29 Dec 15:02`.
pub fn line() -> String {
    if !is_dev() {
        return format!("Version {VERSION}");
    }
    let mut s = format!("Version {VERSION} · dev build");
    if !number().is_empty() {
        s += &format!(" {}", number());
    }
    if !built().is_empty() {
        s += &format!(" · built {}", built());
    }
    s
}
/// Everything, for a tooltip or Settings.
pub fn long() -> String {
    if !is_dev() {
        return format!("Version {VERSION}");
    }
    let (sha, dirty) = (env!("BUILD_SHA"), env!("BUILD_DIRTY") == "1");
    let mut s = line();
    if !sha.is_empty() {
        s += &format!(" · commit {sha}{}", if dirty { " (uncommitted changes)" } else { "" });
    }
    s
}

#[cfg(test)]
mod tests {
    #[test]
    fn dev_builds_say_so_and_releases_do_not() {
        let l = super::line();
        assert!(l.starts_with(&format!("Version {}", super::VERSION)));
        assert_eq!(l.contains("dev build"), cfg!(debug_assertions));
        assert!(super::epoch() > 1_700_000_000);
    }
}
