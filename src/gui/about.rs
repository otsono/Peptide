//! the About dialog: Peptide's version and the open source it is built on, read from `NOTICE.md`
//! (the one place the project's dependencies are credited), so the dialog says what that file says.

const NOTICE: &str = include_str!("../../NOTICE.md");

/// One thing credited: its name, the version and licence `NOTICE.md` gives, and where it lives.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Credit {
    pub name: String,
    pub version: String,
    pub licence: String,
    pub url: String,
}

/// `[label](url)` becomes `label`, and emphasis and code marks go.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let Some(mid) = rest[open..].find("](").map(|i| open + i) else { break };
        let Some(close) = rest[mid..].find(')').map(|i| mid + i) else { break };
        out.push_str(&rest[..open]);
        out.push_str(&rest[open + 1..mid]);
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    out.replace("**", "").replace('`', "")
}

/// The first link in a piece of markdown.
fn first_link(text: &str) -> Option<String> {
    let at = text.find("](https://")? + 2;
    let end = text[at..].find(')')? + at;
    Some(text[at..end].to_string())
}

/// What `NOTICE.md` credits. A bulleted entry names a project and links to it (its second sentence
/// is its licence); a row of the dependency table is a crate, linked to where the row says it lives, or to its page on crates.io. A
/// crate that also has a bulleted entry is listed once, with that entry's link.
pub(super) fn credits() -> Vec<Credit> {
    let mut out: Vec<Credit> = Vec::new();
    let lines: Vec<&str> = NOTICE.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if line.starts_with("* **") {
            let mut whole = line[2..].to_string();
            while i + 1 < lines.len() && lines[i + 1].starts_with("  ") {
                i += 1;
                whole.push(' ');
                whole.push_str(lines[i].trim());
            }
            let bold_end = whole[2..].find("**").map(|e| e + 2).unwrap_or(whole.len());
            let title = plain(&whole[2..bold_end]);
            // (a version written inside the name, as `hscript 2.7.0` is)
            let (name, version) = match title.rsplit_once(' ') {
                Some((n, v)) if v.chars().next().is_some_and(|c| c.is_ascii_digit()) => (n.to_string(), v.to_string()),
                _ => (title.trim_start_matches("the ").to_string(), String::new()),
            };
            // (or right behind it in brackets, as `(0.4, built from ...)` is)
            let version = match whole[bold_end..].trim_start_matches('*').trim_start().strip_prefix('(') {
                Some(v) if version.is_empty() && v.starts_with(|c: char| c.is_ascii_digit()) => v.split([',', ')']).next().unwrap_or("").to_string(),
                _ => version,
            };
            let said = plain(&whole);
            let licence = said.split(". ").nth(1).unwrap_or("").trim_end_matches('.').trim().to_string();
            if let Some(url) = first_link(&whole) {
                out.push(Credit { name, version, licence, url });
            }
        } else if line.starts_with("| ") && !line.starts_with("| crate") && !line.starts_with("|--") {
            let cells: Vec<String> = line.trim_matches('|').split('|').map(|c| plain(c.trim())).collect();
            if cells.len() >= 3 && !out.iter().any(|c| c.name == cells[0]) {
                let licence = cells[2].split(" -- ").next().unwrap_or("").trim().to_string();
                out.push(Credit { url: first_link(line).unwrap_or_else(|| format!("https://crates.io/crates/{}", cells[0])), name: cells[0].clone(), version: cells[1].clone(), licence });
            }
        }
        i += 1;
    }
    out
}

/// What the dialog shows: this build's version and licence, and the credits.
pub(super) fn about_json() -> String {
    let credits: Vec<serde_json::Value> = credits().into_iter()
        .map(|c| serde_json::json!({ "name": c.name, "version": c.version, "licence": c.licence, "url": c.url }))
        .collect();
    serde_json::json!({ "version": env!("CARGO_PKG_VERSION"), "licence": env!("CARGO_PKG_LICENSE"), "credits": credits }).to_string()
}

/// A credit's page, opened in the system's browser. Only a link the credits hold is opened.
pub(super) fn open(url: &str) {
    if !credits().iter().any(|c| c.url == url) { return; }
    let opener = if cfg!(target_os = "macos") { "open" } else if cfg!(target_os = "windows") { "explorer" } else { "xdg-open" };
    let _ = std::process::Command::new(opener).arg(url).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_credits_are_what_the_notice_lists() {
        let all = credits();
        let by = |name: &str| all.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("{name} is not credited"));
        // every crate of the notice's table is there, once
        let rows = NOTICE.lines().filter(|l| l.starts_with("| ") && !l.starts_with("| crate")).count();
        assert!(rows > 20 && all.len() >= rows);
        for c in &all {
            assert!(c.url.starts_with("https://") && !c.licence.is_empty() && !c.name.is_empty(), "{c:?}");
            assert_eq!(all.iter().filter(|o| o.name == c.name).count(), 1, "{} is listed twice", c.name);
        }
        // a project the notice links to keeps that link, and a crate goes to its own page
        assert!(by("swf").url.contains("ruffle"));
        assert_eq!((by("swf").version.as_str(), by("as3_parser").version.as_str()), ("0.4", "1.0.25"));
        assert_eq!((by("hscript").version.as_str(), by("hscript").licence.as_str()), ("2.7.0", "MIT"));
        assert_eq!(by("as3_parser").licence, "Apache-2.0");
        assert_eq!(by("wry").url, "https://crates.io/crates/wry");
        assert_eq!(by("tiny-skia").licence, "BSD-3-Clause");
    }

    #[test]
    fn markdown_is_read_as_plain_text() {
        assert_eq!(plain("part of the [Ruffle](https://example.org/r) project, **`swf`**"), "part of the Ruffle project, swf");
        assert_eq!(first_link("see [a](https://a.example/x) and [b](https://b.example)").as_deref(), Some("https://a.example/x"));
    }
}
