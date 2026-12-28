//! "What's new": `CHANGELOG.md` is embedded at compile time and shown at `/changelog`.
//! Each `## ` heading in the file becomes a card. The text is ours (not model or Garmin text), but it still goes
//! through the same Markdown renderer as everything else, so raw HTML in it would be shown as text.
use super::{
    md,
    pages::{header, pill},
    views::layout,
    Res,
};
use maud::{html, Markup};

const CHANGELOG: &str = include_str!("../../CHANGELOG.md");
/// Version of the running build (from Cargo.toml; the release workflow bumps it).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// `(title, body)` for every `## ` section, in file order. Text before the first section is skipped,
/// and so are sections without a body (an empty "Unreleased" right after a release).
fn sections(text: &str) -> Vec<(String, String)> {
    let text = text.replace("\r\n", "\n");
    text.split("\n## ")
        .skip(1)
        .filter_map(|chunk| {
            let (title, body) = chunk.split_once('\n').unwrap_or((chunk, ""));
            let body = body.trim();
            if body.is_empty() { None } else { Some((title.trim().to_string(), body.to_string())) }
        })
        .collect()
}

fn is_running(title: &str) -> bool {
    title.split_whitespace().next() == Some(VERSION)
}

pub async fn page() -> Res<Markup> {
    let secs = sections(CHANGELOG);
    Ok(layout("What's new", "more", html! {
        (header("What's new", &format!("You are on version {VERSION}"), Some("/more")))
        @for (title, body) in &secs {
            section.card.changelog {
                div style="display:flex;align-items:center;justify-content:space-between;gap:8px" {
                    h2 style="margin:0" { (title) }
                    @if is_running(title) { (pill("Installed", "")) }
                }
                (md::render(body))
            }
        }
        @if secs.is_empty() { p.muted { "No changes recorded yet." } }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_sections_and_skips_preamble_and_empty() {
        let s = sections("# Changelog\n\nintro\n\n## Unreleased\n\n## 0.0.2 - 2026-12-27\n\n### Added\n- a\n\n## 0.0.1 - 2026-12-26\n- b\n");
        assert_eq!(s.len(), 2, "{s:?}");
        assert_eq!(s[0].0, "0.0.2 - 2026-12-27");
        assert!(s[0].1.starts_with("### Added") && s[0].1.ends_with("- a"));
        assert_eq!(s[1], ("0.0.1 - 2026-12-26".to_string(), "- b".to_string()));
    }

    #[test]
    fn the_embedded_file_has_sections() {
        let s = sections(CHANGELOG);
        assert!(!s.is_empty());
        // every released section is "X.Y.Z - date"
        for (t, _) in s.iter().filter(|(t, _)| t != "Unreleased") {
            let v = t.split_whitespace().next().unwrap();
            assert_eq!(v.split('.').count(), 3, "bad heading {t}");
        }
    }

    #[test]
    fn running_version_is_marked() {
        assert!(is_running(&format!("{VERSION} - 2026-01-01")));
        assert!(!is_running("0.0.0-nope - 2026-01-01"));
    }
}
