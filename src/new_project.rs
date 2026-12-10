//! a new project: one of the official Fraymakers templates (character, stage, assist, music),
//! fetched at its latest release and given the name asked for. the template is the format's own
//! example of a whole piece of content, so what comes out opens, packs and loads in the game as
//! the template does.

use serde_json::Value;
use std::path::{Path, PathBuf};

/// the kinds of project there is an official template for.
pub const KINDS: [&str; 4] = ["character", "stage", "assist", "music"];

/// makes `<parent>/<id>/<id>.fraytools` from the latest `kind` template, `id` being `name` made
/// into a resource id. the folder must not hold anything yet.
pub fn create(kind: &str, name: &str, parent: &Path) -> Result<PathBuf, String> {
    if !KINDS.contains(&kind) { return Err(format!("there is no {kind} template")); }
    let repo = format!("Fraymakers/{kind}-template");
    let latest: Value = serde_json::from_slice(&download(&format!("https://api.github.com/repos/{repo}/releases/latest"))?)
        .map_err(|e| format!("the {kind} template's latest release could not be read ({e})"))?;
    let tag = latest["tag_name"].as_str().filter(|t| t.chars().all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c)))
        .ok_or_else(|| format!("the {kind} template names no release"))?;
    let archive = download(&format!("https://codeload.github.com/{repo}/tar.gz/refs/tags/{tag}"))?;
    from_archive(&archive, kind, name, parent)
}

/// a fetch whose failure reads plainly: the full detail goes to the log, the message names the cause.
fn download(url: &str) -> Result<Vec<u8>, String> {
    crate::fray_api::fetch(url).map_err(|detail| {
        eprintln!("peptide: new project: {detail}");
        format!("Couldn't Download Template: {}", fetch_failure(&detail))
    })
}

/// the cause of a failed fetch in a few words, from curl's own exit code in its message.
fn fetch_failure(detail: &str) -> &'static str {
    let code = detail.split("curl: (").nth(1).and_then(|r| r.split(')').next()).and_then(|c| c.trim().parse::<u32>().ok());
    match code {
        Some(5..=7) => "no internet connection",
        Some(28) => "the connection timed out",
        Some(22) => "GitHub refused the request, try again later",
        Some(35 | 51 | 58 | 60) => "the secure connection failed",
        _ if detail.starts_with("curl did not run") => "curl isn't installed",
        _ => "the download failed",
    }
}

/// a resource id from a name: lowercase letters, digits and underscores.
pub fn resource_id(name: &str) -> String {
    let id: String = name.trim().chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
    let id = id.trim_matches('_').to_string();
    if id.is_empty() { "project".into() } else { id }
}

/// unpacks a template's source archive (one top folder holding the project) into a new project
/// folder, renamed: its `.fraytools` file, its own id (the manifest's `resourceId`, which the
/// template also gives its main content and entity and names in its scripts, always as that exact
/// quoted string), and the display name of the content of its kind.
pub fn from_archive(archive: &[u8], kind: &str, name: &str, parent: &Path) -> Result<PathBuf, String> {
    let id = resource_id(name);
    let display = if name.trim().is_empty() { id.clone() } else { name.trim().to_string() };
    let dir = parent.join(&id);
    if dir.read_dir().is_ok_and(|mut d| d.next().is_some()) { return Err(format!("{} already has files in it", dir.display())); }
    let mut files = Vec::new();
    for (path, bytes) in crate::fray_api::archive_bytes(archive, "/")? {
        // (the top folder is the archive's own name; a path that would leave the project is not one of its files)
        let Some((_, rel)) = path.split_once('/') else { continue };
        if rel.is_empty() || rel.contains('\\') || rel.split('/').any(|c| c.is_empty() || c == "..") { continue }
        files.push((rel.to_string(), bytes));
    }
    let project = files.iter().find(|(p, _)| !p.contains('/') && p.ends_with(".fraytools")).map(|(p, _)| p.clone())
        .ok_or("the template has no .fraytools file")?;
    if !files.iter().any(|(p, _)| p == "library/manifest.json") { return Err("the template has no library/manifest.json".into()); }
    let template_id = files.iter().find(|(p, _)| p == "library/manifest.json")
        .and_then(|(_, b)| serde_json::from_slice::<Value>(b).ok()).and_then(|m| m["resourceId"].as_str().map(str::to_string))
        .ok_or("the template's manifest names no resourceId")?;
    let (was, now) = (format!("\"{template_id}\""), format!("\"{id}\""));
    let fraytools = dir.join(format!("{id}.fraytools"));
    for (rel, bytes) in files {
        let text_file = [".hx", ".entity", ".json", ".meta", ".palettes"].iter().any(|e| rel.ends_with(e));
        let mut bytes = match String::from_utf8(bytes) {
            Ok(t) if text_file => t.replace(&was, &now).into_bytes(),
            Ok(t) => t.into_bytes(),
            Err(e) => e.into_bytes(),
        };
        if rel == project {
            let mut v: Value = serde_json::from_slice(&bytes).map_err(|e| format!("{rel}: {e}"))?;
            // (the template's own description of itself is not the new project's)
            if let Some(o) = v.as_object_mut() { for k in ["templateName", "templateDescription", "templateVersion"] { o.remove(k); } }
            bytes = serde_json::to_vec_pretty(&v).map_err(|e| e.to_string())?;
        } else if rel == "library/manifest.json" {
            let mut v: Value = serde_json::from_slice(&bytes).map_err(|e| format!("{rel}: {e}"))?;
            for c in v["content"].as_array_mut().into_iter().flatten() {
                if c["type"] == kind && c.get("name").is_some() { c["name"] = Value::from(display.clone()); }
            }
            bytes = serde_json::to_vec_pretty(&v).map_err(|e| e.to_string())?;
        }
        let to = if rel == project { fraytools.clone() } else { dir.join(&rel) };
        if let Some(up) = to.parent() { std::fs::create_dir_all(up).map_err(|e| format!("{}: {e}", up.display()))?; }
        crate::platform::write_atomic(&to, &bytes).map_err(|e| format!("{}: {e}", to.display()))?;
    }
    Ok(fraytools)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// a gzipped tar of `files` under one top folder, as a template's source archive is.
    fn archive(top: &str, files: &[(&str, &[u8])]) -> Vec<u8> {
        use std::io::Write;
        let mut tar = Vec::new();
        for (path, body) in files {
            let mut head = [0u8; 512];
            let name = format!("{top}/{path}");
            head[..name.len()].copy_from_slice(name.as_bytes());
            head[100..107].copy_from_slice(b"0000644");
            head[124..135].copy_from_slice(format!("{:011o}", body.len()).as_bytes());
            head[156] = b'0';
            tar.extend_from_slice(&head);
            tar.extend_from_slice(body);
            tar.resize(tar.len().div_ceil(512) * 512, 0);
        }
        tar.extend_from_slice(&[0u8; 1024]);
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(&tar).unwrap();
        gz.finish().unwrap()
    }

    #[test]
    fn a_template_becomes_a_project_of_the_name_given() {
        let parent = std::env::temp_dir().join(format!("peptide-newproject-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&parent);
        let manifest = json!({ "resourceId": "charactertemplate", "content": [
            { "id": "charactertemplate", "type": "character", "name": "Fraynkie", "scriptId": "charactertemplateScript" },
            { "id": "charactertemplateAi", "type": "characterAi", "scriptId": "charactertemplateAiScript" } ] }).to_string();
        let stats: &[u8] = b"{\n\tspriteContent: self.getResource().getContent(\"charactertemplate\"),\n\tai: \"charactertemplateAi\"\n}";
        let tgz = archive("character-template-0.3.0", &[
            ("charactertemplate.fraytools", br#"{ "version": 12, "templateName": "Fraymakers Character Template", "publishFolders": [] }"#),
            ("library/manifest.json", manifest.as_bytes()),
            ("library/scripts/Character/CharacterStats.hx", stats),
            ("library/sprites/a.png", &[0x89, b'P', b'N', b'G', 0, 1, 2]),
            ("../outside.txt", b"no"),
        ]);
        let made = from_archive(&tgz, "character", "My Fighter", &parent).unwrap();
        assert_eq!(made, parent.join("my_fighter/my_fighter.fraytools"));
        let project: Value = serde_json::from_slice(&std::fs::read(&made).unwrap()).unwrap();
        assert!(project.get("templateName").is_none() && project["version"] == 12);
        let m: Value = serde_json::from_slice(&std::fs::read(parent.join("my_fighter/library/manifest.json")).unwrap()).unwrap();
        assert_eq!((m["resourceId"].as_str(), m["content"][0]["name"].as_str(), m["content"][0]["id"].as_str(), m["content"][1]["id"].as_str()),
            (Some("my_fighter"), Some("My Fighter"), Some("my_fighter"), Some("charactertemplateAi")), "the template's own id is renamed, and nothing that only starts with it");
        assert_eq!(std::fs::read_to_string(parent.join("my_fighter/library/scripts/Character/CharacterStats.hx")).unwrap(),
            "{\n\tspriteContent: self.getResource().getContent(\"my_fighter\"),\n\tai: \"charactertemplateAi\"\n}");
        assert_eq!(std::fs::read(parent.join("my_fighter/library/sprites/a.png")).unwrap(), vec![0x89, b'P', b'N', b'G', 0, 1, 2], "binary files come over as they are");
        assert!(!parent.join("outside.txt").exists() && !parent.join("my_fighter/charactertemplate.fraytools").exists());
        assert!(from_archive(&tgz, "character", "My Fighter", &parent).is_err(), "a folder already holding files is not written over");
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn a_name_becomes_a_resource_id() {
        assert_eq!(resource_id("  Mega Man X! "), "mega_man_x");
        assert_eq!(resource_id("***"), "project");
    }

    #[test]
    fn a_failed_download_names_its_cause() {
        assert_eq!(fetch_failure("could not fetch https://x: curl: (6) Could not resolve host: x"), "no internet connection");
        assert_eq!(fetch_failure("could not fetch https://x: curl: (22) The requested URL returned error: 403"),
            "GitHub refused the request, try again later");
        assert_eq!(fetch_failure("curl did not run (not found)"), "curl isn't installed");
        assert_eq!(fetch_failure("something else"), "the download failed");
    }
}

#[cfg(test)]
mod live {
    /// fetches the real templates (network): `PEPTIDE_NEW_PROJECT_DIR=<dir> cargo test --bin peptide new_project::live -- --ignored`
    #[test]
    #[ignore]
    fn every_official_template_makes_a_project() {
        let Some(parent) = std::env::var_os("PEPTIDE_NEW_PROJECT_DIR").map(std::path::PathBuf::from) else { return };
        for kind in super::KINDS {
            let made = super::create(kind, &format!("Peptide Test {kind}"), &parent).unwrap();
            let lib = crate::pack::read_library(&made.parent().unwrap().join("library")).unwrap();
            assert_eq!(fra_pack::build(&lib).unwrap().name, format!("peptide_test_{kind}"));
        }
    }
}
