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
/// template also gives its main content and entity, and starts every other id, script and file
/// name of its own with, in any case), and the display name of the content of its kind, whose
/// description is the template's and is left empty.
pub fn from_archive(archive: &[u8], kind: &str, name: &str, parent: &Path) -> Result<PathBuf, String> {
    let id = resource_id(name);
    let display = if name.trim().is_empty() { id.clone() } else { name.trim().to_string() };
    let dir = parent.join(&id);
    if dir.read_dir().is_ok_and(|mut d| d.next().is_some()) { return Err(format!("{} already has files in it", dir.display())); }
    crate::github::unlink(&dir)?;
    let mut files = Vec::new();
    for (path, bytes) in crate::fray_api::archive_bytes(archive, "/")? {
        // (the top folder is the archive's own name; a path that would leave the project is not one of its files)
        let Some((_, rel)) = path.split_once('/') else { continue };
        if rel.is_empty() || rel.contains('\\') || rel.split('/').any(|c| c.is_empty() || c == "..") { continue }
        // (the template's own published package is not the new project's)
        if rel.starts_with("build/") { continue }
        files.push((rel.to_string(), bytes));
    }
    let project = files.iter().find(|(p, _)| !p.contains('/') && p.ends_with(".fraytools")).map(|(p, _)| p.clone())
        .ok_or("the template has no .fraytools file")?;
    if !files.iter().any(|(p, _)| p == "library/manifest.json") { return Err("the template has no library/manifest.json".into()); }
    let template_id = files.iter().find(|(p, _)| p == "library/manifest.json")
        .and_then(|(_, b)| serde_json::from_slice::<Value>(b).ok()).and_then(|m| m["resourceId"].as_str().map(str::to_string))
        .ok_or("the template's manifest names no resourceId")?;
    let fraytools = dir.join(format!("{id}.fraytools"));
    for (rel, bytes) in files {
        let text_file = [".hx", ".entity", ".json", ".meta", ".palettes"].iter().any(|e| rel.ends_with(e));
        let mut bytes = match String::from_utf8(bytes) {
            Ok(t) if text_file => repair(&rename_ids(&t, &template_id, &id)).into_bytes(),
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
                if c["type"] != kind { continue }
                if c.get("name").is_some() { c["name"] = Value::from(display.clone()); }
                if c.get("description").is_some() { c["description"] = Value::from(""); }
                if let Some(d) = c.pointer_mut("/metadata/ui/css/info/description") { *d = Value::from(""); }
            }
            bytes = serde_json::to_vec_pretty(&v).map_err(|e| e.to_string())?;
        }
        let to = if rel == project { fraytools.clone() } else { dir.join(rename_ids(&rel, &template_id, &id)) };
        if let Some(up) = to.parent() { std::fs::create_dir_all(up).map_err(|e| format!("{}: {e}", up.display()))?; }
        crate::platform::write_atomic(&to, &bytes).map_err(|e| format!("{}: {e}", to.display()))?;
    }
    Ok(fraytools)
}

/// `text` with every id that is the template's own id or starts with it (as a whole word, in any
/// case: the character template writes `characterTemplateNspecProjectile` for its
/// `charactertemplate`) made to start with `id` instead.
fn rename_ids(text: &str, template_id: &str, id: &str) -> String {
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let (bytes, want) = (text.as_bytes(), template_id.as_bytes());
    let mut out = String::with_capacity(text.len());
    let (mut i, mut from) = (0, 0);
    while !want.is_empty() && i + want.len() <= bytes.len() {
        if (i == 0 || !word(bytes[i - 1])) && bytes[i..i + want.len()].eq_ignore_ascii_case(want) {
            out.push_str(&text[from..i]);
            out.push_str(id);
            i += want.len();
            from = i;
        } else {
            i += 1;
        }
    }
    out.push_str(&text[from..]);
    out
}

/// mistakes in the official templates, each matched on its exact text so it stops applying once
/// the template itself is fixed.
const REPAIRS: [(&str, &str); 1] = [
    // the stage template's moving platform disposes of a `sprite` it never declares, a script
    // error when a match on the stage ends
    ("function onTeardown(){\n\tsprite.get().dispose();\n\tsprite.set(null);\n}", "function onTeardown(){\n}"),
];

fn repair(text: &str) -> String {
    REPAIRS.iter().fold(text.to_string(), |t, (was, now)| t.replace(was, now))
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
            { "id": "charactertemplate", "type": "character", "name": "Fraynkie", "description": "Just a sweet little baby",
              "scriptId": "charactertemplateScript", "metadata": { "stage": { "hazardVariation": "local::charactertemplate.charactertemplatehazards" },
              "ui": { "css": { "info": { "game": "Fraymakers", "description": "Just a sweet little baby." } } } } },
            { "id": "charactertemplateAi", "type": "characterAi", "scriptId": "charactertemplateAiScript" } ] }).to_string();
        let stats: &[u8] = b"{\n\tspriteContent: self.getResource().getContent(\"charactertemplate\"),\n\tai: \"charactertemplateAi\",\n\
            \tshot: \"characterTemplateNspecProjectile\", other: \"mycharactertemplate\"\n}";
        let teardown: &[u8] = b"var x = 0;\nfunction onTeardown(){\n\tsprite.get().dispose();\n\tsprite.set(null);\n}\n";
        let tgz = archive("character-template-0.3.0", &[
            ("charactertemplate.fraytools", br#"{ "version": 12, "templateName": "Fraymakers Character Template", "publishFolders": [] }"#),
            ("library/manifest.json", manifest.as_bytes()),
            ("library/scripts/Character/CharacterStats.hx", stats),
            ("library/scripts/charactertemplateScript.hx", teardown),
            ("library/scripts/charactertemplateScript.hx.meta", br#"{ "id": "charactertemplateScript" }"#),
            ("library/sprites/a.png", &[0x89, b'P', b'N', b'G', 0, 1, 2]),
            ("build/charactertemplate.fra", b"old"),
            ("../outside.txt", b"no"),
        ]);
        let _store = crate::github::tests::STORE.lock().unwrap_or_else(|e| e.into_inner());
        crate::github::set_link(&parent.join("my_fighter"), Some(json!({ "owner": "me", "repo": "old" }))).unwrap();
        let made = from_archive(&tgz, "character", "My Fighter", &parent).unwrap();
        assert!(crate::github::link(&parent.join("my_fighter")).is_none(), "a repository kept for a project once in that folder is not the new one's");
        assert_eq!(made, parent.join("my_fighter/my_fighter.fraytools"));
        let project: Value = serde_json::from_slice(&std::fs::read(&made).unwrap()).unwrap();
        assert!(project.get("templateName").is_none() && project["version"] == 12);
        let m: Value = serde_json::from_slice(&std::fs::read(parent.join("my_fighter/library/manifest.json")).unwrap()).unwrap();
        assert_eq!((m["resourceId"].as_str(), m["content"][0]["name"].as_str(), m["content"][0]["id"].as_str(), m["content"][1]["id"].as_str()),
            (Some("my_fighter"), Some("My Fighter"), Some("my_fighter"), Some("my_fighterAi")), "the template's own id is renamed, and every id it starts");
        assert_eq!((m["content"][1]["scriptId"].as_str(), m["content"][0]["metadata"]["stage"]["hazardVariation"].as_str()),
            (Some("my_fighterAiScript"), Some("local::my_fighter.my_fighterhazards")), "inside a reference too");
        assert_eq!((m["content"][0]["description"].as_str(), m["content"][0]["metadata"]["ui"]["css"]["info"]["description"].as_str()),
            (Some(""), Some("")), "the template's description is not the project's");
        assert_eq!(std::fs::read_to_string(parent.join("my_fighter/library/scripts/Character/CharacterStats.hx")).unwrap(),
            "{\n\tspriteContent: self.getResource().getContent(\"my_fighter\"),\n\tai: \"my_fighterAi\",\n\
            \tshot: \"my_fighterNspecProjectile\", other: \"mycharactertemplate\"\n}", "in any case, and only as the start of an id");
        assert_eq!(std::fs::read_to_string(parent.join("my_fighter/library/scripts/my_fighterScript.hx.meta")).unwrap(), r#"{ "id": "my_fighterScript" }"#);
        assert_eq!(std::fs::read_to_string(parent.join("my_fighter/library/scripts/my_fighterScript.hx")).unwrap(),
            "var x = 0;\nfunction onTeardown(){\n}\n", "the stage template's undeclared sprite is repaired");
        assert!(!parent.join("my_fighter/library/scripts/charactertemplateScript.hx").exists() && !parent.join("my_fighter/build").exists());
        assert_eq!(std::fs::read(parent.join("my_fighter/library/sprites/a.png")).unwrap(), vec![0x89, b'P', b'N', b'G', 0, 1, 2], "binary files come over as they are");
        assert!(!parent.join("outside.txt").exists() && !parent.join("my_fighter/charactertemplate.fraytools").exists());
        assert!(from_archive(&tgz, "character", "My Fighter", &parent).is_err(), "a folder already holding files is not written over");
        let _ = std::fs::remove_dir_all(&parent);
    }

    /// each kind there is a template for makes a library that packs under the new id, with nothing
    /// left of the template's own
    #[test]
    fn every_kind_of_template_makes_a_project_that_packs() {
        let parent = std::env::temp_dir().join(format!("peptide-newkinds-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&parent);
        let _store = crate::github::tests::STORE.lock().unwrap_or_else(|e| e.into_inner());
        for kind in KINDS {
            let t = format!("{kind}template");
            let camel = format!("{kind}Template");
            let manifest = json!({ "resourceId": t, "content": [{ "id": t, "type": kind, "name": "Made Up", "scriptId": format!("{t}Script") }] }).to_string();
            let script = format!("var own = self.getResource().getContent(\"{t}\");\nvar other = \"{camel}Other\";\n");
            let entity = json!({ "id": t, "guid": "g-entity", "version": 14, "tags": [], "plugins": [], "pluginMetadata": {}, "export": true,
                "animations": [{ "$id": "a", "name": "idle", "layers": ["l"], "pluginMetadata": {} }], "layers": [{ "$id": "l", "name": "Scripts", "type": "FRAME_SCRIPT", "language": "", "hidden": false, "locked": false, "keyframes": ["k"], "pluginMetadata": {} }],
                "keyframes": [{ "$id": "k", "type": "FRAME_SCRIPT", "length": 2, "code": format!("// {t}Script"), "pluginMetadata": {} }], "symbols": [], "paletteMap": { "paletteCollection": null, "paletteMap": null }, "terrains": [], "tilesets": [] }).to_string();
            let palettes = json!({ "id": format!("{t}Costumes"), "guid": "g-palettes", "colors": [], "maps": [], "imageAsset": null, "version": 2, "tags": [], "plugins": [], "pluginMetadata": {}, "export": true }).to_string();
            let meta = |id: String, guid: &str| json!({ "id": id, "guid": guid, "language": "hscript", "export": true, "tags": [], "plugins": [], "pluginMetadata": {}, "version": 1 }).to_string();
            let tgz = archive(&format!("{kind}-template-1.0.0"), &[
                (&format!("{t}.fraytools"), br#"{ "version": 12, "publishFolders": [] }"#),
                ("library/manifest.json", manifest.as_bytes()),
                ("library/manifest.json.meta", meta(t.clone(), "g-manifest").as_bytes()),
                (&format!("library/scripts/{t}/{camel}.hx"), script.as_bytes()),
                (&format!("library/scripts/{t}/{camel}.hx.meta"), meta(format!("{t}Script"), "g-script").as_bytes()),
                (&format!("library/entities/{t}.entity"), entity.as_bytes()),
                (&format!("library/{t}.palettes"), palettes.as_bytes()),
            ]);
            let made = from_archive(&tgz, kind, &format!("Peptide Test {kind}"), &parent).unwrap();
            let id = format!("peptide_test_{kind}");
            assert_eq!(made, parent.join(&id).join(format!("{id}.fraytools")));
            let packed = fra_pack::build(&crate::pack::read_library(&made.parent().unwrap().join("library")).unwrap()).unwrap();
            assert_eq!(packed.name, id);
            let (mut dirs, mut files) = (vec![made.parent().unwrap().to_path_buf()], vec![]);
            while let Some(d) = dirs.pop() { for p in std::fs::read_dir(&d).unwrap().flatten().map(|e| e.path()) { if p.is_dir() { dirs.push(p) } else { files.push(p) } } }
            assert_eq!(files.len(), 7, "{files:?}");
            for p in files {
                let text = format!("{} {}", p.display(), std::fs::read_to_string(&p).unwrap()).to_ascii_lowercase();
                assert!(!text.contains(&t) && (text.contains(&id)), "the {kind} template's id is left in {}: {text}", p.display());
            }
        }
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
