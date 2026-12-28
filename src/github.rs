//! a project kept on github: signing in, a repository made for the project (public or private), and
//! the project's files sent to it as they are saved. every call is github's own rest api over the
//! system's `curl`, so neither git nor anything else has to be installed.
//!
//! - signing in: "sign in with github", github's device flow for an app with no server of its own: the
//!   browser opens github's page, the code peptide shows is pasted there, and github hands peptide a
//!   token. it is kept in peptide's config folder, readable by this user alone.
//! - github is the app's, not a project's: the account, how new repositories are made and whether
//!   saves are sent, and which repository each project is kept in, all live in peptide's config
//!   folder (`github-projects.json`). nothing is written into a project for it.
//! - a sync: the files that changed since the last one (by their git blob hash) and the ones gone,
//!   as one commit on top of what the branch has now. what someone else changed there in other
//!   files is kept. syncs asked for while one runs are done as one more after it.

use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const API: &str = "https://api.github.com";
/// the oauth app peptide signs in as (its client id is public; device flow needs no secret).
/// `PEPTIDE_GITHUB_CLIENT_ID` overrides it
const CLIENT_ID: &str = "Ov23liBow3hJ7KChnuK4";
/// a file past this is not sent (github refuses blobs over 100 MB)
const MAX_FILE: u64 = 50 * 1024 * 1024;
/// what is never sent, on top of the project's own `.gitignore`
const DEFAULT_IGNORE: &str = ".DS_Store\nThumbs.db\n*.fra\n.peptide-trash/\n.peptide.tmp.*\n/source/beside/\n/source/packages/\n";

// ── talking to github ──

/// one call to github: its status and its body as json (null when it has none)
pub trait Remote {
    fn call(&self, method: &str, url: &str, body: Option<&Value>) -> Result<(u16, Value), String>;
}

/// github itself, by `curl`, the token handed over on curl's stdin so it is never in a process list
pub struct Curl { pub token: Option<String> }

impl Remote for Curl {
    fn call(&self, method: &str, url: &str, body: Option<&Value>) -> Result<(u16, Value), String> {
        let q = |s: &str| format!("\"{}\"", s.replace(['\r', '\n'], " ").replace('\\', "\\\\").replace('"', "\\\""));
        let mut cfg = format!("url = {}\nrequest = {}\nsilent\nshow-error\nproto = \"=https\"\nmax-time = 120\nuser-agent = \"peptide\"\n\
            header = \"Accept: application/vnd.github+json\"\nheader = \"X-GitHub-Api-Version: 2022-11-28\"\nwrite-out = \"\\n%{{http_code}}\"\n", q(url), q(method));
        if let Some(t) = &self.token { cfg += &format!("header = {}\n", q(&format!("Authorization: Bearer {t}"))); }
        // (a body can be a picture's worth of base64: it goes in a file of its own, not on the command line)
        let body_file = match body {
            Some(b) => {
                let p = std::env::temp_dir().join(format!("peptide-gh-{}-{}.json", std::process::id(), next_id()));
                write_private(&p, serde_json::to_string(b).map_err(|e| e.to_string())?.as_bytes())?;
                cfg += &format!("header = \"Content-Type: application/json\"\ndata-binary = {}\n", q(&format!("@{}", p.display())));
                Some(p)
            }
            None => None,
        };
        let out = run_curl(&cfg);
        if let Some(p) = body_file { let _ = std::fs::remove_file(p); }
        let text = out?;
        let (body, code) = text.rsplit_once('\n').unwrap_or(("", text.as_str()));
        let code: u16 = code.trim().parse().map_err(|_| format!("github gave no status ({})", text.chars().take(200).collect::<String>()))?;
        Ok((code, serde_json::from_str(body).unwrap_or(Value::Null)))
    }
}

fn run_curl(cfg: &str) -> Result<String, String> {
    use std::io::Write;
    let mut child = crate::platform::no_console(std::process::Command::new("curl").args(["-K", "-"])).stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().map_err(|e| format!("curl did not run ({e})"))?;
    child.stdin.take().ok_or("curl took no input")?.write_all(cfg.as_bytes()).map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() && out.stdout.is_empty() { return Err(format!("could not reach github: {}", String::from_utf8_lossy(&out.stderr).trim())); }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn next_id() -> u64 { use std::sync::atomic::{AtomicU64, Ordering}; static N: AtomicU64 = AtomicU64::new(0); N.fetch_add(1, Ordering::Relaxed) }

/// a file only this user can read (a token, or a body on its way to github), written whole or left as it was
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(d) = path.parent() { std::fs::create_dir_all(d).map_err(|e| e.to_string())?; }
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut tmp = path.as_os_str().to_os_string(); tmp.push(format!(".{}.{}.tmp", std::process::id(), next_id()));
        let _ = std::fs::remove_file(&tmp);
        let done = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)
            .and_then(|mut f| { f.write_all(bytes)?; f.sync_all() }).and_then(|()| std::fs::rename(&tmp, path));
        if done.is_err() { let _ = std::fs::remove_file(&tmp); }
        done.map_err(|e| e.to_string())
    }
    #[cfg(not(unix))]
    { crate::platform::write_atomic(path, bytes).map_err(|e| e.to_string()) }
}

/// what github said went wrong, said plainly
fn why(code: u16, body: &Value) -> String {
    let msg = body["message"].as_str().unwrap_or("");
    let more = body["errors"].as_array().and_then(|e| e.first()).and_then(|e| e["message"].as_str().or(e["code"].as_str())).unwrap_or("");
    match code {
        401 => "github no longer accepts the sign-in: sign in again".into(),
        403 | 404 if msg.contains("Resource not accessible") || code == 404 => "github says this account cannot reach that repository".into(),
        _ => format!("github said {code}: {msg}{}", if more.is_empty() { String::new() } else { format!(" ({more})") }),
    }
}

fn ok(r: Result<(u16, Value), String>) -> Result<Value, String> {
    let (code, body) = r?; if (200..300).contains(&code) { Ok(body) } else { Err(why(code, &body)) }
}

// ── OS keychain storage for GitHub OAuth tokens ──

mod keychain {
    const SERVICE: &str = "dev.peptide.github";
    const ACCOUNT: &str = "oauth-token";

    fn disabled() -> bool {
        cfg!(test) || std::env::var_os("PEPTIDE_NO_KEYCHAIN").is_some()
    }

    pub fn store(token: &str) -> Result<(), String> {
        if disabled() { return Err("keychain disabled".into()); }
        let clean: String = token.chars().filter(|c| !c.is_control()).collect();
        if clean.is_empty() { return Err("empty token".into()); }
        store_os(&clean)
    }

    pub fn load() -> Result<String, String> {
        if disabled() { return Err("keychain disabled".into()); }
        load_os()
    }

    pub fn delete() {
        if disabled() { return; }
        delete_os();
    }

    #[cfg(target_os = "macos")]
    fn store_os(token: &str) -> Result<(), String> {
        use std::io::Write;
        use std::process::{Command, Stdio};
        let mut child = Command::new("/usr/bin/security")
            .arg("-i")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let escaped = token.replace('\\', "\\\\").replace('"', "\\\"");
        if let Some(mut stdin) = child.stdin.take() {
            let line = format!("add-generic-password -U -s \"{SERVICE}\" -a \"{ACCOUNT}\" -w \"{escaped}\"\n");
            stdin.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
        }
        let out = child.wait_with_output().map_err(|e| e.to_string())?;
        if out.status.success() { Ok(()) }
        else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
    }

    #[cfg(target_os = "macos")]
    fn load_os() -> Result<String, String> {
        let out = std::process::Command::new("/usr/bin/security")
            .args(["find-generic-password", "-s", SERVICE, "-a", ACCOUNT, "-w"])
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() { return Err("not found in keychain".into()); }
        let tok = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if tok.is_empty() { Err("empty keychain entry".into()) } else { Ok(tok) }
    }

    #[cfg(target_os = "macos")]
    fn delete_os() {
        let _ = std::process::Command::new("/usr/bin/security")
            .args(["delete-generic-password", "-s", SERVICE, "-a", ACCOUNT])
            .output();
    }

    #[cfg(target_os = "linux")]
    fn store_os(token: &str) -> Result<(), String> {
        use std::io::Write;
        use std::process::{Command, Stdio};
        let mut child = Command::new("secret-tool")
            .args(["store", "--label=Peptide GitHub", "service", SERVICE, "account", ACCOUNT])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(token.as_bytes()).map_err(|e| e.to_string())?;
        }
        let out = child.wait_with_output().map_err(|e| e.to_string())?;
        if out.status.success() { Ok(()) }
        else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
    }

    #[cfg(target_os = "linux")]
    fn load_os() -> Result<String, String> {
        let out = std::process::Command::new("secret-tool")
            .args(["lookup", "service", SERVICE, "account", ACCOUNT])
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() { return Err("not found in keychain".into()); }
        let tok = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if tok.is_empty() { Err("empty keychain entry".into()) } else { Ok(tok) }
    }

    #[cfg(target_os = "linux")]
    fn delete_os() {
        let _ = std::process::Command::new("secret-tool")
            .args(["clear", "service", SERVICE, "account", ACCOUNT])
            .output();
    }

    #[cfg(windows)]
    fn target_wide() -> Vec<u16> {
        format!("{SERVICE}/{ACCOUNT}").encode_utf16().chain(std::iter::once(0)).collect()
    }

    #[cfg(windows)]
    fn store_os(token: &str) -> Result<(), String> {
        use windows_sys::Win32::Security::Credentials::{CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CredWriteW};
        let mut target = target_wide();
        let mut user: Vec<u16> = ACCOUNT.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = token.as_bytes();
        let cred = CREDENTIALW {
            Flags: 0,
            Type: CRED_TYPE_GENERIC,
            TargetName: target.as_mut_ptr(),
            Comment: std::ptr::null_mut(),
            LastWritten: windows_sys::Win32::Foundation::FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 },
            CredentialBlobSize: bytes.len() as u32,
            CredentialBlob: bytes.as_ptr() as *mut u8,
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            AttributeCount: 0,
            Attributes: std::ptr::null_mut(),
            TargetAlias: std::ptr::null_mut(),
            UserName: user.as_mut_ptr(),
        };
        if unsafe { CredWriteW(&cred, 0) } != 0 { Ok(()) } else { Err("CredWriteW failed".into()) }
    }

    #[cfg(windows)]
    fn load_os() -> Result<String, String> {
        use windows_sys::Win32::Security::Credentials::{CREDENTIALW, CRED_TYPE_GENERIC, CredFree, CredReadW};
        let target = target_wide();
        let mut ptr: *mut CREDENTIALW = std::ptr::null_mut();
        if unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr) } == 0 || ptr.is_null() {
            return Err("not found in credential store".into());
        }
        let tok = unsafe {
            let slice = std::slice::from_raw_parts((*ptr).CredentialBlob, (*ptr).CredentialBlobSize as usize);
            String::from_utf8_lossy(slice).trim().to_string()
        };
        unsafe { CredFree(ptr as *const _); }
        if tok.is_empty() { Err("empty credential entry".into()) } else { Ok(tok) }
    }

    #[cfg(windows)]
    fn delete_os() {
        use windows_sys::Win32::Security::Credentials::{CRED_TYPE_GENERIC, CredDeleteW};
        let target = target_wide();
        unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0); }
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    fn store_os(_token: &str) -> Result<(), String> { Err("unsupported platform".into()) }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    fn load_os() -> Result<String, String> { Err("unsupported platform".into()) }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    fn delete_os() {}
}

// ── signing in ──

// (the tests keep theirs apart from the user's)
fn peptide_dir() -> Option<PathBuf> { if cfg!(test) { return Some(std::env::temp_dir().join(format!("peptide-gh-store-{}", std::process::id()))) } dirs::config_dir().map(|d| d.join("peptide")) }
fn auth_path() -> Option<PathBuf> { peptide_dir().map(|d| d.join("github.json")) }

fn persist_account_with(path: &Path, meta: &Value, token: &str, store_fn: impl Fn(&str) -> Result<(), String>) -> Result<(), String> {
    let mut doc = meta.clone();
    if let Some(obj) = doc.as_object_mut() {
        obj.remove("token");
        if store_fn(token).is_ok() {
            obj.insert("keychain".into(), json!(true));
        } else {
            obj.remove("keychain");
            obj.insert("token".into(), json!(token));
        }
    }
    write_private(path, doc.to_string().as_bytes())
}

fn resolve_token_with(path: &Path, store_fn: impl Fn(&str) -> Result<(), String>, load_fn: impl Fn() -> Result<String, String>) -> Option<(String, String)> {
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    let login = v["login"].as_str().unwrap_or("").to_string();
    if let Some(tok) = v["token"].as_str().map(str::to_string).filter(|s| !s.is_empty()) {
        // migrate legacy plaintext tokens into the OS keychain when available
        if store_fn(&tok).is_ok() {
            if let Some(obj) = v.as_object_mut() {
                obj.remove("token");
                obj.insert("keychain".into(), json!(true));
                let _ = write_private(path, v.to_string().as_bytes());
            }
        }
        return Some((tok, login));
    }
    if v["keychain"].as_bool() == Some(true) {
        return load_fn().ok().map(|tok| (tok, login));
    }
    None
}

/// the token and the account it is for, where this user has signed in
pub fn signed_in() -> Option<(String, String)> {
    resolve_token_with(&auth_path()?, keychain::store, keychain::load)
}
fn account() -> Option<Value> {
    let p = auth_path()?;
    let v: Value = serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()?;
    (v["token"].is_string() || v["keychain"].as_bool() == Some(true)).then_some(v)
}

fn keep_token(token: &str) -> Result<String, String> {
    let me = ok(Curl { token: Some(token.to_string()) }.call("GET", &format!("{API}/user"), None))?;
    let login = me["login"].as_str().ok_or("github did not say who signed in")?.to_string();
    let meta = json!({ "login": login, "name": me["name"], "avatar": me["avatar_url"] });
    persist_account_with(&auth_path().ok_or("no config folder")?, &meta, token, keychain::store)?;
    Ok(login)
}

pub fn sign_out() {
    keychain::delete();
    if let Some(p) = auth_path() { let _ = std::fs::remove_file(p); }
}

fn client_id() -> String { std::env::var("PEPTIDE_GITHUB_CLIENT_ID").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| CLIENT_ID.to_string()) }

/// sign in with github. `code` is told the code to paste and the page to paste it on. returns the account's name
pub fn sign_in(code: impl Fn(&str, &str)) -> Result<String, String> {
    let id = client_id();
    let form = |url: &str, fields: &[(&str, &str)]| -> Result<Value, String> {
        let body: String = fields.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("&");
        let cfg = format!("url = \"{url}\"\nrequest = \"POST\"\nsilent\nshow-error\nproto = \"=https\"\nmax-time = 30\nuser-agent = \"peptide\"\nheader = \"Accept: application/json\"\ndata = \"{body}\"\n");
        serde_json::from_str(&run_curl(&cfg)?).map_err(|e| format!("github's sign-in answered oddly ({e})"))
    };
    let start = form("https://github.com/login/device/code", &[("client_id", &id), ("scope", "repo")])?;
    let (Some(device), Some(user_code), Some(page)) = (start["device_code"].as_str(), start["user_code"].as_str(), start["verification_uri"].as_str()) else {
        return Err(format!("github would not start a sign-in: {}", start["error_description"].as_str().unwrap_or("no reason given")));
    };
    code(user_code, page);
    let mut every = start["interval"].as_u64().unwrap_or(5);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(start["expires_in"].as_u64().unwrap_or(900));
    while std::time::Instant::now() < until {
        // (github's device flow has no event to wait on: it is asked again after the interval it names, and no sooner)
        std::thread::sleep(std::time::Duration::from_secs(every));
        let got = form("https://github.com/login/oauth/access_token", &[("client_id", &id), ("device_code", device), ("grant_type", "urn:ietf:params:oauth:grant-type:device_code")])?;
        if let Some(t) = got["access_token"].as_str() { return keep_token(t); }
        match got["error"].as_str() {
            Some("authorization_pending") => {}
            Some("slow_down") => every = got["interval"].as_u64().unwrap_or(every + 5),
            Some("access_denied") => return Err("the sign-in was turned down on github".into()),
            Some("expired_token") => break,
            other => return Err(format!("github's sign-in stopped: {}", other.unwrap_or("no reason given"))),
        }
    }
    Err("the code ran out before it was typed: sign in again".into())
}

// ── the project's link ──

fn store_path() -> Option<PathBuf> { peptide_dir().map(|d| d.join("github-projects.json")) }

/// the store's file as it is: none where there is none yet, an error where it cannot be read
fn store_file() -> Result<Option<Value>, String> {
    let path = store_path().ok_or("no config folder")?;
    let said = |e: String| format!("{} could not be read: {e}", path.display());
    match std::fs::read(&path) {
        Ok(b) => serde_json::from_slice(&b).map_err(|e| said(e.to_string())).and_then(|v: Value| if v.is_object() { Ok(Some(v)) } else { Err(said("it holds no settings".into())) }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(said(e.to_string())),
    }
}

/// the app's github settings and each project's repository, by the project's folder
fn store() -> Value {
    let mut v = store_file().ok().flatten().unwrap_or_else(|| json!({})); if !v["projects"].is_object() { v["projects"] = json!({}); }
    if !v["prefs"].is_object() { v["prefs"] = json!({}); }
    if v["prefs"]["private"].is_null() { v["prefs"]["private"] = json!(true); }
    if v["prefs"]["sync"].is_null() { v["prefs"]["sync"] = json!(true); }
    v
}

/// the store read, changed and written as one step. one that cannot be read is kept beside the new one
fn change_store(change: impl FnOnce(&mut Value)) -> Result<Value, String> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let path = store_path().ok_or("no config folder")?;
    if store_file().is_err() { std::fs::rename(&path, path.with_extension("unread.json")).map_err(|e| format!("{}: {e}", path.display()))?; }
    let mut v = store(); change(&mut v);
    write_private(&path, serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?.as_bytes())?;
    Ok(v)
}
fn key(dir: &Path) -> String { dir.to_string_lossy().into_owned() }

/// new repositories private or public, and saves sent as they are made or not
pub fn prefs() -> Value { store()["prefs"].clone() }
pub fn set_prefs(private: Option<bool>, sync: Option<bool>) -> Result<Value, String> {
    Ok(change_store(|v| {
        if let Some(p) = private { v["prefs"]["private"] = json!(p); }
        if let Some(on) = sync { v["prefs"]["sync"] = json!(on); }
    })?["prefs"].clone())
}

/// the repository the project in this folder is kept in: owner, repo, branch, private
pub fn link(dir: &Path) -> Option<Value> { let v = store(); v["projects"][key(dir)].is_object().then(|| v["projects"][key(dir)].clone()) }

pub(crate) fn set_link(dir: &Path, g: Option<Value>) -> Result<(), String> {
    change_store(|v| match g { Some(g) => v["projects"][key(dir)] = g, None => { v["projects"].as_object_mut().map(|o| o.remove(&key(dir))); } }).map(|_| ())
}

/// whether this project's saves go to github as it is saved: its own switch, else the default (`None` goes back to the default)
pub fn set_sync(dir: &Path, on: Option<bool>) -> Result<(), String> {
    if link(dir).is_none() { return Err("this project is not on github".into()) }
    change_store(|v| if let Some(g) = v["projects"][key(dir)].as_object_mut() {
        match on { Some(b) => { g.insert("sync".into(), json!(b)); } None => { g.remove("sync"); } }
    }).map(|_| ())
}
fn syncs(dir: &Path) -> bool {
    match link(dir) { None => false, Some(g) => g["sync"].as_bool().unwrap_or(prefs()["sync"].as_bool() != Some(false)) }
}

/// a repository name github takes, from the project's folder name
pub fn repo_name(folder: &str) -> String {
    let mut s: String = folder.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' { c } else { '-' }).collect();
    while s.contains("--") { s = s.replace("--", "-"); }
    let s = s.trim_matches(|c| c == '-' || c == '.').to_string();
    if s.is_empty() { "fraymakers-project".into() } else { s.chars().take(100).collect() }
}

/// a new repository for the project, public or private, linked to it and sent its files
pub fn create(r: &dyn Remote, dir: &Path, name: &str, private: bool) -> Result<Value, String> {
    let name = repo_name(name);
    let made = ok(r.call("POST", &format!("{API}/user/repos"), Some(&json!({ "name": name, "private": private, "auto_init": true, "description": "a Fraymakers project, kept with Peptide" }))))?;
    let (Some(owner), Some(repo)) = (made["owner"]["login"].as_str(), made["name"].as_str()) else { return Err("github made the repository but did not say where".into()) };
    let g = json!({ "owner": owner, "repo": repo, "branch": made["default_branch"].as_str().unwrap_or("main"), "private": private });
    set_link(dir, Some(g.clone()))?;
    let _ = std::fs::remove_file(state_path(dir));
    Ok(g)
}

/// the repositories the account can send to, the last sent to first
pub fn repos(r: &dyn Remote) -> Result<Value, String> {
    let all = ok(r.call("GET", &format!("{API}/user/repos?per_page=100&sort=pushed"), None))?;
    Ok(all.as_array().into_iter().flatten().filter(|x| x["permissions"]["push"].as_bool() != Some(false))
        .filter_map(|x| Some(json!({ "name": x["full_name"].as_str()?, "private": x["private"].as_bool().unwrap_or(false) }))).collect())
}

/// the project kept in a repository that is there already (`owner/repo`). a file both have counts as the
/// repository's, so the first sync sends this side's where they differ and brings here what only the repository has
pub fn adopt(r: &dyn Remote, dir: &Path, full: &str) -> Result<Value, String> {
    let base = format!("{API}/repos/{full}");
    let at = ok(r.call("GET", &base, None))?;
    let (Some(owner), Some(repo)) = (at["owner"]["login"].as_str(), at["name"].as_str()) else { return Err("github did not say whose repository that is".into()) };
    let branch = at["default_branch"].as_str().unwrap_or("main");
    let head = ok(r.call("GET", &format!("{base}/git/ref/heads/{branch}"), None))?;
    let head = head["object"]["sha"].as_str().ok_or("github did not say where the branch is")?;
    let tree = tree_of(r, &base, head, dir)?;
    let local = local(dir)?.files;
    let g = json!({ "owner": owner, "repo": repo, "branch": branch, "private": at["private"].as_bool().unwrap_or(false) });
    set_link(dir, Some(g.clone()))?;
    // (no version reached yet, so the first sync reads the repository whole)
    State { files: tree.into_iter().filter(|(p, _)| local.contains_key(p)).collect(), ..State::default() }.keep(dir)?;
    Ok(g)
}

/// the repository made public or private
pub fn set_private(r: &dyn Remote, dir: &Path, private: bool) -> Result<Value, String> {
    let g = link(dir).ok_or("the project is not on github")?;
    ok(r.call("PATCH", &format!("{API}/repos/{}/{}", g["owner"].as_str().unwrap_or(""), g["repo"].as_str().unwrap_or("")), Some(&json!({ "private": private }))))?;
    change_store(|v| if let Some(g) = v["projects"][key(dir)].as_object_mut() { g.insert("private".into(), json!(private)); }).map(|v| v["projects"][key(dir)].clone())
}

/// the project no longer kept on github (the repository itself stays). also for a folder a new project is put in:
/// the link and what was last synced are kept by the folder's path, and were the old one's
pub fn unlink(dir: &Path) -> Result<(), String> {
    let _ = std::fs::remove_file(state_path(dir));
    if link(dir).is_none() { return Ok(()) }
    set_link(dir, None)
}

// ── what a sync sends ──

/// the hash git gives a file's bytes
pub fn blob_sha(bytes: &[u8]) -> String {
    let mut h = Sha1::new(); h.update(format!("blob {}\0", bytes.len()).as_bytes()); h.update(bytes);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// a `.gitignore`'s plain patterns: `name`, `*.ext`, `dir/`, `/from/the/top`, `#` comments
pub struct Ignore { pats: Vec<(String, bool, bool)> }      // (pattern, a folder only, from the top only)

impl Ignore {
    pub fn read(text: &str) -> Ignore {
        Ignore { pats: text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with('!'))
            .map(|l| { let dir = l.ends_with('/'); let top = l.starts_with('/'); (l.trim_matches('/').to_string(), dir, top || l.trim_end_matches('/').contains('/')) }).collect() }
    }
    /// whether a path (with `/` between its parts) is ignored; `dir` when it is a folder
    pub fn skips(&self, rel: &str, dir: bool) -> bool {
        let name = rel.rsplit('/').next().unwrap_or(rel);
        self.pats.iter().any(|(p, only_dir, top)| (!only_dir || dir) && if *top { glob(p, rel) } else { glob(p, name) })
    }
    /// the project's own, on top of what is never sent
    fn of(dir: &Path) -> Result<Ignore, String> {
        let own = match std::fs::read(dir.join(".gitignore")) {
            Ok(b) => String::from_utf8_lossy(&b).into_owned(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(format!(".gitignore could not be read: {e}")),
        };
        Ok(Ignore::read(&format!("{DEFAULT_IGNORE}{own}")))
    }
    /// whether a file is ignored, by its own name or by a folder it is in
    fn covers(&self, p: &str) -> bool {
        let parts: Vec<&str> = p.split('/').collect();
        (1..=parts.len()).any(|n| self.skips(&parts[..n].join("/"), n < parts.len()))
    }
}

/// `*` within one part of a path, `?` one character
fn glob(p: &str, s: &str) -> bool {
    let (p, s): (Vec<char>, Vec<char>) = (p.chars().collect(), s.chars().collect());
    fn go(p: &[char], s: &[char]) -> bool {
        match p.first() {
            None => s.is_empty(),
            Some('*') => (0..=s.len()).take_while(|&i| i == 0 || s[i - 1] != '/').any(|i| go(&p[1..], &s[i..])),
            Some('?') => !s.is_empty() && s[0] != '/' && go(&p[1..], &s[1..]),
            Some(c) => s.first() == Some(c) && go(&p[1..], &s[1..]),
        }
    }
    go(&p, &s)
}

/// the project's files as they are on this disk
struct Local {
    /// each file to keep, by its path from the project's folder: its blob hash, and where it is
    files: BTreeMap<String, (String, PathBuf)>,
    /// the ones past `MAX_FILE`: kept in step, never sent
    big: Vec<String>,
    links: Vec<String>,
    ignore: Ignore,
}
impl Local {
    /// a path the sync leaves alone: ignored, or a link to somewhere else (or under one)
    fn skips(&self, p: &str) -> bool { self.ignore.covers(p) || self.links.iter().any(|l| p.strip_prefix(l.as_str()).is_some_and(|r| r.is_empty() || r.starts_with('/'))) }
}

/// the blob hash of the file at `path` (none where there is no file)
fn file_sha(path: &Path) -> std::io::Result<Option<String>> {
    use std::io::ErrorKind::{NotADirectory, NotFound};
    let mut f = match std::fs::File::open(path) { Ok(f) => f, Err(e) if matches!(e.kind(), NotFound | NotADirectory) => return Ok(None), Err(e) => return Err(e) };
    let mut h = Sha1::new(); h.update(format!("blob {}\0", f.metadata()?.len()).as_bytes());
    let mut part = [0; 65536];
    loop {
        match std::io::Read::read(&mut f, &mut part) {
            Ok(0) => break,
            Ok(n) => h.update(&part[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(Some(h.finalize().iter().map(|b| format!("{b:02x}")).collect()))
}

/// every file of the project, read. one that cannot be is an error: left out, it would read as deleted
fn local(dir: &Path) -> Result<Local, String> {
    fn walk(root: &Path, d: &Path, out: &mut Local) -> Result<(), String> {
        let said = |p: &Path, e: std::io::Error| format!("{} could not be read, so nothing was synced: {e}", p.display());
        let mut items = std::fs::read_dir(d).and_then(|r| r.collect::<Result<Vec<_>, _>>()).map_err(|e| said(d, e))?; items.sort_by_key(|e| e.file_name());
        for e in items {
            let p = e.path(); let Ok(rel) = p.strip_prefix(root) else { continue };
            let rel = rel.to_string_lossy().replace('\\', "/"); let ty = e.file_type().map_err(|e| said(&p, e))?;
            if rel == ".git" || rel.starts_with(".git/") || out.ignore.skips(&rel, ty.is_dir()) { continue }
            if ty.is_symlink() { out.links.push(rel); continue }
            if ty.is_dir() { walk(root, &p, out)?; continue }
            let sha = file_sha(&p).and_then(|s| s.ok_or_else(|| std::io::ErrorKind::NotFound.into())).map_err(|e| said(&p, e))?;
            if e.metadata().map_err(|e| said(&p, e))?.len() > MAX_FILE { out.big.push(rel.clone()); }
            out.files.insert(rel, (sha, p));
        }
        Ok(())
    }
    let mut out = Local { files: BTreeMap::new(), big: Vec::new(), links: Vec::new(), ignore: Ignore::of(dir)? };
    walk(dir, dir, &mut out)?;
    Ok(out)
}

/// a commit's message: what it changed, named
pub fn message(sent: &[String], gone: &[String]) -> String {
    let short = |p: &String| p.rsplit('/').next().unwrap_or(p).to_string();
    let list = |v: &[String]| { let mut s = v.iter().take(3).map(short).collect::<Vec<_>>().join(", "); if v.len() > 3 { s += &format!(" and {} more", v.len() - 3); } s };
    match (sent.is_empty(), gone.is_empty()) {
        (false, true) => format!("update {}", list(sent)),
        (true, false) => format!("remove {}", list(gone)),
        _ => format!("update {}; remove {}", list(sent), list(gone)),
    }
}

// ── a sync ──

fn state_path(dir: &Path) -> PathBuf {
    use sha2::Digest as _;
    let key: String = sha2::Sha256::digest(dir.to_string_lossy().as_bytes()).iter().take(12).map(|b| format!("{b:02x}")).collect();
    peptide_dir().unwrap_or_else(std::env::temp_dir).join("github-sync").join(format!("{key}.json"))
}

/// what the last sync left: the version it reached, each file's id in it, what both sides changed and is
/// still to be chosen (`waiting`: the file's id there and what in it is left), the choices made (`picks`), and the
/// `.gitignore` it was made with (`ignore`)
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct State {
    commit: Option<String>,
    #[serde(default)] files: BTreeMap<String, String>,
    #[serde(default)] waiting: BTreeMap<String, Waiting>,
    #[serde(default)] picks: BTreeMap<String, BTreeMap<String, String>>,
    #[serde(default)] ignore: Option<String>,
}
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Waiting { theirs: Option<String>, left: Vec<String> }
impl State {
    fn read(dir: &Path) -> State { std::fs::read_to_string(state_path(dir)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default() }
    fn keep(&self, dir: &Path) -> Result<(), String> { write_private(&state_path(dir), serde_json::to_string(self).map_err(|e| e.to_string())?.as_bytes()) }
    /// how many files wait for a choice (the ones held along with them are not asked about)
    fn asked(&self) -> usize { self.waiting.values().filter(|w| !w.left.is_empty()).count() }
}

/// a path that stays inside the project
fn inside(p: &str) -> bool { !p.contains('\\') && !p.is_empty() && !Path::new(p).is_absolute() && !p.split('/').any(|c| c == ".." || c.is_empty()) && crate::places::goes_down(Path::new(p)) }

/// a file kept in `.peptide-trash` beside the project's files, under `stamp`: moved there, or copied where another
/// is about to be written over it
fn trash(dir: &Path, stamp: &str, p: &str, at: &Path, copy: bool) -> Result<(), String> {
    let to = dir.join(".peptide-trash").join(stamp).join(p);
    if let Some(up) = to.parent() { std::fs::create_dir_all(up).map_err(|e| e.to_string())?; }
    if copy { std::fs::copy(at, &to).map(|_| ()) } else { std::fs::rename(at, &to) }.map_err(|e| format!("{p}: {e}"))
}
/// a folder of the trash not used yet, named for now
fn fresh_stamp(dir: &Path) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    (0..).map(|n| if n == 0 { now.to_string() } else { format!("{now}-{n}") }).find(|s| !dir.join(".peptide-trash").join(s).exists()).unwrap_or_default()
}

/// every file a version holds, by its id (the ones the project ignores left out)
fn tree_of(r: &dyn Remote, base: &str, at: &str, dir: &Path) -> Result<BTreeMap<String, String>, String> {
    let t = ok(r.call("GET", &format!("{base}/git/trees/{at}?recursive=1"), None))?;
    if t["truncated"].as_bool() == Some(true) { return Err("the repository holds more files than github lists at once".into()) }
    let ignore = Ignore::of(dir)?;
    Ok(t["tree"].as_array().into_iter().flatten().filter(|e| e["type"] == "blob")
        .filter_map(|e| Some((e["path"].as_str()?.to_string(), e["sha"].as_str()?.to_string())))
        .filter(|(p, _)| inside(p) && !p.starts_with(".git/") && !ignore.covers(p)).collect())
}

/// the project's changes sent as one commit. returns the commit (none when there was nothing to send)
#[cfg(test)]
fn sync(r: &dyn Remote, dir: &Path) -> Result<Option<Value>, String> { send(r, dir, None, false, &mut Default::default()) }

/// held while the sync's state is read, worked from and written
static STATE: Mutex<()> = Mutex::new(());

/// a sync, its commit saying `said` instead of naming what it changed. both ways: each file is told from where
/// it was at the last sync. what only they changed is brought here, what only this side changed is sent, and what
/// both changed is put together (`github_merge`), or waits to be chosen and is neither sent nor touched until then.
/// `brought` gets the paths written or taken away here, also where the sync then fails. a folder that has lost its
/// project file or most of what was synced is not sent, unless it is `restoring`
fn send(r: &dyn Remote, dir: &Path, said: Option<String>, restoring: bool, brought: &mut BTreeSet<String>) -> Result<Option<Value>, String> {
    let g = link(dir).ok_or("the project is not on github")?;
    let base = format!("{API}/repos/{}/{}", g["owner"].as_str().unwrap_or(""), g["repo"].as_str().unwrap_or(""));
    let branch = g["branch"].as_str().unwrap_or("main").to_string();
    let _one = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let mut joined = 0usize;
    let mut given = BTreeSet::new();
    // (if the branch or a file here moves while this is made, all of it is done again from what there is then)
    'pass: for _ in 0..3 {
        let head = ok(r.call("GET", &format!("{base}/git/ref/heads/{branch}"), None))?;
        let head = head["object"]["sha"].as_str().ok_or("github did not say where the branch is")?.to_string();
        let mut st = State::read(dir);
        let here = local(dir)?;
        let mut now: BTreeMap<String, String> = here.files.iter().map(|(p, (s, _))| (p.clone(), s.clone())).collect();
        // (a file left out of the sync is let go of, not taken away)
        st.files.retain(|p, _| !here.skips(p)); st.waiting.retain(|p, _| !here.skips(p));
        if !restoring {
            let project = |m: &BTreeMap<String, String>| m.keys().any(|p| p.ends_with(".fraytools"));
            if project(&st.files) && !project(&now) { return Err("the project file is missing from its folder, so nothing was synced".into()) }
            // (one moved is still here under another name, and one deleted in the editor is in the trash)
            let held: BTreeSet<&String> = now.values().collect();
            let bins: Vec<PathBuf> = std::fs::read_dir(dir.join(".peptide-trash")).into_iter().flatten().flatten().map(|e| e.path()).collect();
            let lost = st.files.iter().filter(|(p, s)| !now.contains_key(*p) && !held.contains(s) && !bins.iter().any(|b| b.join(p).is_file())).count();
            if lost * 2 > st.files.len() { return Err("most of the project's files are missing from its folder, so nothing was synced".into()) }
        }
        // (an ignore list changed since, here or by what the last sync brought, can bring in files that sync knew nothing of)
        let known = st.commit.as_deref() == Some(head.as_str()) && st.ignore.as_ref() == now.get(".gitignore");
        st.ignore = now.get(".gitignore").cloned();
        let mut theirs = if known { st.files.clone() } else { tree_of(r, &base, &head, dir)? };
        // (what waits is theirs as it was when it was found, whatever the last sync is counted from)
        if known {
            for (p, w) in &st.waiting { match &w.theirs { Some(s) => { theirs.insert(p.clone(), s.clone()); } None => { theirs.remove(p); } } }
        }
        theirs.retain(|p, _| !here.skips(p));
        let paths: BTreeSet<String> = st.files.keys().chain(now.keys()).chain(theirs.keys()).cloned().collect();
        // (a file and its .meta are decided together, and so are names that differ by capitals alone: many disks hold those as one file)
        let mut units: BTreeMap<String, Vec<&String>> = BTreeMap::new();
        for p in &paths { units.entry(p.strip_suffix(".meta").unwrap_or(p).to_lowercase()).or_default().push(p); }
        // (everything is read from github before a file here is touched, so a call that fails leaves the project whole)
        let mut bring: Vec<(String, Option<Vec<u8>>, bool)> = Vec::new();       // (path, what it becomes, whether what is here is kept in the trash first)
        let (mut waiting, mut settled) = (BTreeMap::new(), 0);
        for unit in units.values() {
            let of = |p: &String| (st.files.get(p), now.get(p), theirs.get(p));
            // (gone or renamed on one side and changed on the other: one choice, for all of it)
            let asked = unit.iter().find(|p| {
                let (b, m, t) = of(p);
                m != b && ((t != b && m.is_some() != t.is_some()) || (m.is_some() && t.is_none()
                    && unit.iter().any(|q| { let (qb, qm, qt) = of(q); q != *p && q.to_lowercase() == p.to_lowercase() && qm.is_none() && qt.is_some() && qt != qb })))
            });
            let chosen = asked.and_then(|p| st.picks.get(*p)?.get(*p)).map(|v| v == "theirs");
            let (mut its, mut held, mut put) = (Vec::new(), Vec::new(), 0);
            // (a trail script brought up to date as the project was opened, and not changed here otherwise, is not a change
            // of this side's: theirs is taken as it is)
            let trail_only_updated = |p: &str| -> Result<bool, String> {
                let (b, m, t) = of(&p.to_string());
                let (Some(b), Some(_), Some(_), true) = (b, m, t, p.ends_with(".hx")) else { return Ok(false) };
                let mine = here.files.get(p).map(|(_, at)| std::fs::read(at)).transpose().map_err(|e| format!("{p}: {e}"))?;
                Ok(crate::trail_update::only_updated(&blob(r, &base, b)?, &mine.unwrap_or_default()))
            };
            for p in unit {
                let (b, m, t) = of(p);
                if m == t { continue }
                let mut left = Vec::new();
                if let Some(first) = asked {
                    match chosen {
                        Some(true) => its.push(((*p).clone(), t.map(|s| blob(r, &base, s)).transpose()?, true)),
                        Some(false) => {}
                        None => if first == p { left.push((*p).clone()); },
                    }
                } else if m == b || (t != b && trail_only_updated(p)?) {
                    its.push(((*p).clone(), t.map(|s| blob(r, &base, s)).transpose()?, m != b));
                } else if t != b {
                    let picks: BTreeMap<String, crate::github_merge::Pick> = st.picks.get(*p).into_iter().flatten()
                        .map(|(k, v)| (k.clone(), if v == "theirs" { crate::github_merge::Pick::Theirs } else { crate::github_merge::Pick::Mine })).collect();
                    let (was, mine, their) = (b.map(|s| blob(r, &base, s)).transpose()?, here.files.get(*p).map(|(_, at)| std::fs::read(at)).transpose().map_err(|e| format!("{p}: {e}"))?, t.map(|s| blob(r, &base, s)).transpose()?);
                    let made = crate::github_merge::file(p, was.as_deref(), mine.as_deref(), their.as_deref(), &picks);
                    if made.left.is_empty() {
                        put += 1;
                        if made.bytes.as_deref().map(blob_sha).as_ref() != m { its.push(((*p).clone(), made.bytes, true)); }
                    }
                    left = made.left;
                }
                held.push(((*p).clone(), Waiting { theirs: t.cloned(), left }));
            }
            if held.iter().any(|(_, w)| !w.left.is_empty()) { waiting.extend(held); continue }
            settled += put + usize::from(chosen.is_some());
            bring.append(&mut its);
        }
        // the files here are touched from here on, with no save or file change let in between
        let saving = crate::gui::SAVE_LOCK.lock();
        if link(dir).is_none_or(|n| n["owner"] != g["owner"] || n["repo"] != g["repo"]) { return Err("the project is no longer kept in that repository".into()) }
        for (p, _, _) in &bring {
            let sha = file_sha(&dir.join(p)).map_err(|e| format!("{p}: {e}"))?;
            if sha.as_ref() == now.get(p) { continue }
            // (the same file under its other spelling, on a disk that takes the two as one)
            let twin = now.iter().find(|(k, s)| !now.contains_key(p) && sha.as_ref() == Some(s) && k.to_lowercase() == p.to_lowercase()).map(|(k, _)| k);
            match twin {
                Some(k) if bring.iter().any(|(q, b, _)| q == k && b.is_none()) => {}
                Some(k) => return Err(format!("{p} and {k} are one file on this disk: rename one of them on github")),
                None => continue 'pass,      // (saved since it was read)
            }
        }
        // (what is kept is copied before anything is touched, and what goes away goes before what is written: a name
        // changed by capitals alone is one file on many disks)
        let stamp = fresh_stamp(dir);
        for (p, bytes, keep) in &bring {
            let at = dir.join(p); if *keep && bytes.is_some() && at.is_file() { trash(dir, &stamp, p, &at, true)?; }
        }
        for (p, _, _) in bring.iter().filter(|b| b.1.is_none()) {
            let at = dir.join(p); if at.is_file() { trash(dir, &stamp, p, &at, false)?; }
            now.remove(p); brought.insert(p.clone());
        }
        for (p, bytes, _) in &bring {
            let (Some(b), to) = (bytes, dir.join(p)) else { continue };
            if let Some(up) = to.parent() { std::fs::create_dir_all(up).map_err(|e| e.to_string())?; }
            crate::platform::write_atomic(&to, b).map_err(|e| format!("{p}: {e}"))?;
            now.insert(p.clone(), blob_sha(b)); brought.insert(p.clone());
        }
        // what is the same on both sides now is where the next sync is counted from; what waits keeps where it was
        for p in &paths {
            if waiting.contains_key(p) { continue }
            st.picks.remove(p);
            match theirs.get(p) { Some(s) => { st.files.insert(p.clone(), s.clone()); } None => { st.files.remove(p); } }
        }
        st.waiting = waiting; st.commit = Some(head.clone()); joined += settled;
        st.keep(dir)?;
        drop(saving);
        let held = |p: &String| st.waiting.contains_key(p);
        let (big, sent): (Vec<String>, Vec<String>) = now.iter().filter(|(p, s)| !held(p) && st.files.get(*p) != Some(s)).map(|(p, _)| p.clone()).partition(|p| here.big.contains(p));
        let gone: Vec<String> = st.files.keys().filter(|p| !held(p) && !now.contains_key(*p)).cloned().collect();
        let asked = st.asked();
        let said_what = |sha: Option<&str>| json!({ "sha": sha, "files": sent.len() + gone.len(), "got": brought.len(), "paths": brought, "joined": joined, "waiting": asked, "big": big,
            "url": sha.map(|s| format!("https://github.com/{}/{}/commit/{s}", g["owner"].as_str().unwrap_or(""), g["repo"].as_str().unwrap_or(""))) });
        if sent.is_empty() && gone.is_empty() { return Ok((!brought.is_empty() || !st.waiting.is_empty() || !big.is_empty()).then(|| said_what(None))) }
        for p in &sent {
            use base64::Engine;
            if given.contains(&now[p]) { continue }
            let bytes = std::fs::read(dir.join(p)).map_err(|e| format!("{p}: {e}"))?;
            if blob_sha(&bytes) != now[p] { continue 'pass }
            let up = ok(r.call("POST", &format!("{base}/git/blobs"), Some(&json!({ "content": base64::engine::general_purpose::STANDARD.encode(&bytes), "encoding": "base64" }))))?;
            if up["sha"].as_str() != Some(now[p].as_str()) { return Err(format!("github stored {p} as something else")); }
            given.insert(now[p].clone());
        }
        let entries: Vec<Value> = sent.iter().map(|p| json!({ "path": p, "mode": "100644", "type": "blob", "sha": now[p] }))
            .chain(gone.iter().map(|p| json!({ "path": p, "mode": "100644", "type": "blob", "sha": null }))).collect();
        let pc = ok(r.call("GET", &format!("{base}/git/commits/{head}"), None))?;
        let tree = ok(r.call("POST", &format!("{base}/git/trees"), Some(&json!({ "base_tree": pc["tree"]["sha"], "tree": entries }))))?;
        let commit = ok(r.call("POST", &format!("{base}/git/commits"), Some(&json!({ "message": said.clone().unwrap_or_else(|| message(&sent, &gone)), "tree": tree["sha"], "parents": [head] }))))?;
        let sha = commit["sha"].as_str().ok_or("github made no commit")?.to_string();
        let (code, body) = r.call("PATCH", &format!("{base}/git/refs/heads/{branch}"), Some(&json!({ "sha": sha, "force": false })))?;
        if code == 422 { continue }      // (the branch moved meanwhile)
        if !(200..300).contains(&code) { return Err(why(code, &body)); }
        for p in &sent { st.files.insert(p.clone(), now[p].clone()); }
        for p in &gone { st.files.remove(p); }
        st.commit = Some(sha.clone());
        st.keep(dir)?;
        return Ok(Some(said_what(Some(&sha))));
    }
    Err("the project kept changing while it was synced: try again".into())
}

/// what both sides changed, chosen: `item` of the file at `path` (an animation's name, `github_merge::SETTINGS`, or
/// the path itself for a file chosen whole) is this side's or theirs. the next sync puts the file together with it
pub fn choose(dir: &Path, path: &str, item: &str, theirs: bool) -> Result<(), String> {
    let _one = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let mut st = State::read(dir);
    st.picks.entry(path.to_string()).or_default().insert(item.to_string(), if theirs { "theirs" } else { "mine" }.to_string());
    st.keep(dir)
}

/// what is on github and not here yet: how many versions, and who made them
pub fn incoming(r: &dyn Remote, dir: &Path) -> Result<Value, String> {
    let (base, branch) = repo(dir)?;
    let Some(last) = State::read(dir).commit else { return Ok(json!({ "versions": 0, "who": [] })) };
    let c = ok(r.call("GET", &format!("{base}/compare/{last}...{}", url_path(&branch)), None))?;
    let mut who: Vec<String> = c["commits"].as_array().into_iter().flatten().filter_map(|x| x["author"]["login"].as_str().or(x["commit"]["author"]["name"].as_str()).map(str::to_string)).collect();
    who.sort(); who.dedup();
    Ok(json!({ "versions": c["ahead_by"].as_u64().unwrap_or(0), "who": who }))
}

/// a repository's project brought into a new folder `to` and kept there from then on (`owner/repo`)
pub fn fetch(r: &dyn Remote, full: &str, to: &Path, said: impl Fn(usize, usize)) -> Result<Value, String> {
    if std::fs::read_dir(to).is_ok_and(|mut d| d.next().is_some()) { return Err(format!("{} already has files in it", to.display())) }
    let base = format!("{API}/repos/{full}");
    let at = ok(r.call("GET", &base, None))?;
    let (Some(owner), Some(repo)) = (at["owner"]["login"].as_str(), at["name"].as_str()) else { return Err("github did not say whose repository that is".into()) };
    let branch = at["default_branch"].as_str().unwrap_or("main");
    let head = ok(r.call("GET", &format!("{base}/git/ref/heads/{branch}"), None))?;
    let head = head["object"]["sha"].as_str().ok_or("the repository has nothing in it yet")?.to_string();
    let tree = tree_of(r, &base, &head, to)?;
    for (n, (p, s)) in tree.iter().enumerate() {
        said(n, tree.len());
        let bytes = blob(r, &base, s)?;
        let at = to.join(p);
        if let Some(up) = at.parent() { std::fs::create_dir_all(up).map_err(|e| e.to_string())?; }
        std::fs::write(&at, bytes).map_err(|e| format!("{p}: {e}"))?;
    }
    let g = json!({ "owner": owner, "repo": repo, "branch": branch, "private": at["private"].as_bool().unwrap_or(false) });
    set_link(to, Some(g))?;
    // (a file the project's own ignore list names, now that the list is here, is not one the sync keeps)
    let local = local(to)?.files;
    State { commit: Some(head), files: tree.iter().filter(|(p, _)| local.contains_key(*p)).map(|(p, s)| (p.clone(), s.clone())).collect(), ..State::default() }.keep(to)?;
    let project = tree.keys().find(|p| p.ends_with(".fraytools") && !p.contains('/')).or_else(|| tree.keys().find(|p| p.ends_with(".fraytools")));
    Ok(json!({ "project": project.map(|p| to.join(p)), "files": tree.len() }))
}

// ── its versions ──

/// where the project's repository is on github, and its branch
fn repo(dir: &Path) -> Result<(String, String), String> {
    let g = link(dir).ok_or("the project is not on github")?;
    Ok((format!("{API}/repos/{}/{}", g["owner"].as_str().unwrap_or(""), g["repo"].as_str().unwrap_or("")), g["branch"].as_str().unwrap_or("main").to_string()))
}

/// a path as it goes in a url: each part of it escaped, the slashes between kept
fn url_path(p: &str) -> String {
    p.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// one stored file's bytes, by its id
fn blob(r: &dyn Remote, base: &str, sha: &str) -> Result<Vec<u8>, String> {
    use base64::Engine;
    let b = ok(r.call("GET", &format!("{base}/git/blobs/{sha}"), None))?;
    let text: String = b["content"].as_str().ok_or("github sent the file without its content")?.chars().filter(|c| !c.is_whitespace()).collect();
    base64::engine::general_purpose::STANDARD.decode(text).map_err(|e| e.to_string())
}

/// the file at `path` as it was in the version `at` (none where that version has no such file)
fn file_at(r: &dyn Remote, base: &str, at: &str, path: &str) -> Result<Option<Vec<u8>>, String> {
    let (code, body) = r.call("GET", &format!("{base}/contents/{}?ref={at}", url_path(path)), None)?;
    if code == 404 { return Ok(None) }
    if !(200..300).contains(&code) { return Err(why(code, &body)) }
    body["sha"].as_str().map(|s| blob(r, base, s)).transpose()
}

/// the project's versions, newest first: each one's id, what it says and when it was made
pub fn history(r: &dyn Remote, dir: &Path) -> Result<Value, String> {
    let (base, branch) = repo(dir)?;
    let list = ok(r.call("GET", &format!("{base}/commits?sha={}&per_page=50", url_path(&branch)), None))?;
    Ok(Value::Array(list.as_array().into_iter().flatten().map(|c| json!({
        "sha": c["sha"], "message": c["commit"]["message"].as_str().unwrap_or("").lines().next().unwrap_or(""),
        "date": c["commit"]["committer"]["date"], "url": c["html_url"],
        "who": c["author"]["login"].as_str().or(c["commit"]["author"]["name"].as_str()),
    })).collect()))
}

/// an entity's animations by name, each with all it shows written into it (its layers, their keyframes and the symbols
/// those show), as the format lays them out, and without the ids that only tie the parts together
pub fn animations(e: &Value) -> BTreeMap<String, Value> {
    let by_id = |list: &str| -> BTreeMap<String, Value> { e[list].as_array().into_iter().flatten().filter_map(|x| Some((x["$id"].as_str()?.to_string(), x.clone()))).collect() };
    let (layers, keys, syms) = (by_id("layers"), by_id("keyframes"), by_id("symbols"));
    let bare = |mut v: Value| { if let Some(o) = v.as_object_mut() { o.remove("$id"); } v };
    let each = |ids: &Value, from: &BTreeMap<String, Value>| -> Vec<Value> { ids.as_array().into_iter().flatten().filter_map(|i| from.get(i.as_str()?).cloned()).collect() };
    e["animations"].as_array().into_iter().flatten().filter_map(|a| {
        let name = a["name"].as_str()?.to_string();
        let ls: Vec<Value> = each(&a["layers"], &layers).into_iter().map(|l| {
            let ks: Vec<Value> = each(&l["keyframes"], &keys).into_iter().map(|mut k| {
                if let Some(s) = k["symbol"].as_str().and_then(|s| syms.get(s)) { k["symbol"] = bare(s.clone()); }
                bare(k)
            }).collect();
            let mut l = bare(l); l["keyframes"] = Value::Array(ks); l
        }).collect();
        let mut a = bare(a.clone()); a["layers"] = Value::Array(ls);
        Some((name, a))
    }).collect()
}

/// which animations an entity gained, lost and changed between two of its versions (none where it had no version)
pub fn animation_changes(old: Option<&Value>, new: Option<&Value>) -> Value {
    let (o, n) = (old.map(animations).unwrap_or_default(), new.map(animations).unwrap_or_default());
    json!({
        "added": n.keys().filter(|k| !o.contains_key(*k)).collect::<Vec<_>>(),
        "removed": o.keys().filter(|k| !n.contains_key(*k)).collect::<Vec<_>>(),
        "changed": n.iter().filter(|(k, v)| o.get(*k).is_some_and(|w| w != *v)).map(|(k, _)| k).collect::<Vec<_>>(),
    })
}

/// what one version changed: each file, and in each entity, which animations
pub fn version(r: &dyn Remote, dir: &Path, sha: &str) -> Result<Value, String> {
    let (base, _) = repo(dir)?;
    let c = ok(r.call("GET", &format!("{base}/commits/{sha}"), None))?;
    let parent = c["parents"][0]["sha"].as_str().map(str::to_string);
    let read = |b: Option<Vec<u8>>| b.and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let mut files = Vec::new();
    for f in c["files"].as_array().into_iter().flatten() {
        let path = f["filename"].as_str().unwrap_or("").to_string();
        let mut one = json!({ "path": path, "status": f["status"] });
        // (an entity's animations are read from both sides of the change; a version of very many is listed by file only)
        if path.ends_with(".entity") && files.len() < 40 {
            let new = if f["status"] == "removed" { None } else { f["sha"].as_str().map(|s| blob(r, &base, s)).transpose()? };
            let before = f["previous_filename"].as_str().unwrap_or(&path).to_string();
            let old = match (&parent, f["status"] == "added") { (Some(p), false) => file_at(r, &base, p, &before)?, _ => None };
            one["animations"] = animation_changes(read(old).as_ref(), read(new).as_ref());
        }
        files.push(one);
    }
    Ok(json!({ "sha": sha, "files": files }))
}

/// the project as it was in the version `sha`, or one file of it (`only`). what the project has now is sent first, so
/// it is a version too and nothing is lost; what could not be sent and is written over, and the files that version did not
/// have, go to `.peptide-trash` beside them. a file too big to send is in no version, so one it lacks stays where it is.
/// the project as restored is then sent as a version of its own
pub fn restore(r: &dyn Remote, dir: &Path, sha: &str, only: Option<&str>) -> Result<Value, String> {
    let mut brought = BTreeSet::new();
    send(r, dir, None, true, &mut brought).map_err(|e| format!("what the project has now could not be sent first, so nothing was restored: {e}"))?;
    let (base, _) = repo(dir)?;
    let c = ok(r.call("GET", &format!("{base}/git/commits/{sha}"), None))?;
    let tree = c["tree"]["sha"].as_str().ok_or("github did not say what that version holds")?;
    let t = ok(r.call("GET", &format!("{base}/git/trees/{tree}?recursive=1"), None))?;
    if t["truncated"].as_bool() == Some(true) { return Err("that version holds more files than github lists at once".into()) }
    let want: BTreeMap<String, String> = t["tree"].as_array().into_iter().flatten()
        .filter(|e| e["type"] == "blob")
        .filter_map(|e| Some((e["path"].as_str()?.to_string(), e["sha"].as_str()?.to_string())))
        .filter(|(p, _)| only.is_none_or(|o| o == p))
        .collect();
    let here = local(dir)?;
    let have = &here.files;
    // Download every needed blob before touching disk so a mid-restore network failure never
    // leaves the project half-restored.
    let mut fetched: Vec<(&String, Vec<u8>)> = Vec::new();
    for (p, s) in &want {
        // (one ignored here is not the sync's to put back, unless it is the one asked for)
        if !inside(p) || (only.is_none() && here.skips(p)) { continue }
        if have.get(p).map(|h| &h.0) == Some(s) { continue }
        let bytes = blob(r, &base, s)?;
        fetched.push((p, bytes));
    }
    let (mut put, mut moved) = (0, 0);
    {
        let _one = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let _saving = crate::gui::SAVE_LOCK.lock();
        // (another project can have been put in this folder while the version was read)
        if repo(dir).ok().is_none_or(|(now, _)| now != base) { return Err("the project is no longer kept in that repository".into()) }
        let mut st = State::read(dir);
        let stamp = fresh_stamp(dir);
        for (p, _) in &fetched {
            let to = dir.join(p);
            let is = file_sha(&to).map_err(|e| format!("{p}: {e}"))?;
            if is.is_some() && is.as_ref() != st.files.get(*p) { trash(dir, &stamp, p, &to, true)?; }
        }
        for (p, (_, at)) in have {
            if want.contains_key(p) || here.big.contains(p) || only.is_some_and(|o| o != p) || !at.is_file() { continue }
            trash(dir, &stamp, p, at, false)?; brought.insert(p.clone());
            moved += 1;
        }
        for (p, mut bytes) in fetched {
            let to = dir.join(p);
            // (one file alone, from before the project's files carried Peptide's notes: it keeps the ones it has)
            let notes = |b: &[u8]| serde_json::from_slice::<Value>(b).ok().map(|v| (v["pluginMetadata"][crate::native_project::NOTES].clone(), v));
            if let (Some(_), Some((kept, _)), Some((Value::Null, mut v))) = (only, std::fs::read(&to).ok().and_then(|b| notes(&b)), notes(&bytes)) {
                if kept.is_object() && v.is_object() {
                    if !v["pluginMetadata"].is_object() { v["pluginMetadata"] = json!({}); }
                    v["pluginMetadata"][crate::native_project::NOTES] = kept;
                    bytes = serde_json::to_vec_pretty(&v).map_err(|e| e.to_string())?;
                }
            }
            if let Some(up) = to.parent() { std::fs::create_dir_all(up).map_err(|e| e.to_string())?; }
            crate::platform::write_atomic(&to, &bytes).map_err(|e| format!("{p}: {e}"))?;
            brought.insert(p.clone());
            put += 1;
        }
        // (what waited for a choice has had it: the version restored, on top of theirs)
        let unit = |p: &str| p.strip_suffix(".meta").unwrap_or(p).to_lowercase();
        let (settled, waiting): (BTreeMap<_, _>, BTreeMap<_, _>) = std::mem::take(&mut st.waiting).into_iter().partition(|(p, _)| only.is_none_or(|o| unit(o) == unit(p)));
        for (p, w) in settled {
            st.picks.remove(&p);
            match w.theirs { Some(s) => { st.files.insert(p, s); } None => { st.files.remove(&p); } }
        }
        st.waiting = waiting;
        st.keep(dir)?;
    }
    let short = &sha[..sha.len().min(7)];
    let said = match only { Some(p) => format!("restore {} from {short}", p.rsplit('/').next().unwrap_or(p)), None => format!("restore the project from {short}") };
    let sent = send(r, dir, Some(said), true, &mut brought)?;
    Ok(json!({ "files": put, "trashed": moved, "paths": brought, "commit": sent }))
}

// ── syncing as the project is saved ──

#[derive(Default)]
struct Running { on: bool, again: bool }
fn running() -> &'static Mutex<BTreeMap<PathBuf, Running>> { static R: OnceLock<Mutex<BTreeMap<PathBuf, Running>>> = OnceLock::new(); R.get_or_init(Default::default) }

/// a sync of the project in this folder, if it is on github and saves are sent (or `asked`), told to `say`
/// as it goes: `{ state: "syncing" | "synced" | "error", ... }`. one asked for while one runs is done after it
pub fn sync_soon(dir: &Path, asked: bool, say: impl Fn(Value) + Send + 'static) {
    if let Err(e) = store_file() { return say(json!({ "state": "error", "message": e })) }
    if link(dir).is_none() || (!asked && !syncs(dir)) { return }
    let Some((token, _)) = signed_in() else { return say(json!({ "state": "error", "message": "sign in to github to sync" })) };
    {
        let mut r = running().lock().unwrap_or_else(|e| e.into_inner());
        let me = r.entry(dir.to_path_buf()).or_default();
        if me.on { me.again = true; return }
        me.on = true;
    }
    let dir = dir.to_path_buf();
    std::thread::spawn(move || loop {
        say(json!({ "state": "syncing" }));
        let mut brought = BTreeSet::new();
        say(match send(&Curl { token: Some(token.clone()) }, &dir, None, false, &mut brought) {
            Ok(c) => json!({ "state": "synced", "commit": c }),
            // (what was brought before it stopped is here, and the page has to read it)
            Err(e) => json!({ "state": "error", "message": e, "commit": (!brought.is_empty()).then(|| json!({ "got": brought.len(), "paths": brought, "waiting": State::read(&dir).asked() })) }),
        });
        let mut r = running().lock().unwrap_or_else(|e| e.into_inner());
        let me = r.entry(dir.clone()).or_default();
        if me.again { me.again = false; continue }
        me.on = false; break;
    });
}

/// what the settings show: the account, whether this build can sign in, the app's github settings, and
/// for each project asked about, its repository and the last commit sent
pub fn status(dirs: &[PathBuf]) -> Value {
    let a = account();
    let projects: serde_json::Map<String, Value> = dirs.iter().map(|d| {
        let (st, link) = (State::read(d), link(d));
        // (what differs here from what was last synced, and which of it is too big to send; none where the folder cannot be read)
        let unsent: Option<(usize, Vec<String>)> = link.as_ref().and_then(|_| local(d).ok()).map(|here| {
            let changed: Vec<&String> = here.files.iter().filter(|(p, (s, _))| !st.waiting.contains_key(*p) && st.files.get(*p) != Some(s)).map(|(p, _)| p).collect();
            let gone = st.files.keys().filter(|p| !st.waiting.contains_key(*p) && !here.files.contains_key(*p) && !here.skips(p)).count();
            (changed.len() + gone, changed.into_iter().filter(|p| here.big.contains(p)).cloned().collect())
        });
        (key(d), json!({ "link": link, "synced": st.commit, "unsent": unsent.as_ref().map(|u| u.0), "big": unsent.map(|u| u.1), "name": repo_name(&d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
            "waiting": st.waiting.into_iter().filter(|(_, w)| !w.left.is_empty()).map(|(p, w)| json!({ "path": p, "left": w.left })).collect::<Vec<_>>(), "git": d.join(".git").exists() }))
    }).collect();
    json!({ "login": a.as_ref().and_then(|a| a["login"].as_str()), "name": a.as_ref().map(|a| a["name"].clone()), "avatar": a.as_ref().map(|a| a["avatar"].clone()),
            "prefs": prefs(), "projects": projects })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn a_blob_hashes_as_git_hashes_it() {
        assert_eq!(blob_sha(b""), "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391");
        assert_eq!(blob_sha(b"hello\n"), "ce013625030ba8dba906f756967f9e9ca394464a");
    }

    #[test]
    fn a_gitignore_s_plain_patterns_are_kept() {
        let ig = Ignore::read("# art in progress\n*.psd\nbuild/\n/notes.txt\nlibrary/tmp\n");
        assert!(ig.skips("art.psd", false) && ig.skips("library/sprites/a.psd", false));
        assert!(ig.skips("build", true) && !ig.skips("build", false));
        assert!(ig.skips("notes.txt", false) && !ig.skips("library/notes.txt", false));
        assert!(ig.skips("library/tmp", true) && !ig.skips("other/library/tmp", true));
        assert!(!ig.skips("library/mario.entity", false));
    }

    #[test]
    fn a_repository_name_is_one_github_takes() {
        assert_eq!(repo_name("Mario Bros (v2)"), "Mario-Bros-v2");
        assert_eq!(repo_name("  "), "fraymakers-project");
        assert_eq!(repo_name("dreamland_64"), "dreamland_64");
    }


    /// the tests that link a project write the app's own store: one at a time
    pub(crate) static STORE: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// github, as far as a sync goes: blobs, a branch, trees and commits, kept in memory
    struct Fake { calls: RefCell<Vec<(String, String, Value)>>, head: RefCell<String>, moved_once: RefCell<bool>, blobs: RefCell<BTreeMap<String, Vec<u8>>>, tree: RefCell<Value>, at_head: RefCell<Value>, during: RefCell<Option<Box<dyn FnOnce()>>> }      // (`during`: done as a blob is asked for)
    impl Fake { fn new() -> Fake { Fake { calls: RefCell::new(vec![]), head: RefCell::new("init".into()), moved_once: RefCell::new(false), blobs: RefCell::new(BTreeMap::new()), tree: RefCell::new(json!([])), at_head: RefCell::new(json!([])), during: RefCell::new(None) } } }
    impl Remote for Fake {
        fn call(&self, method: &str, url: &str, body: Option<&Value>) -> Result<(u16, Value), String> {
            let b = body.cloned().unwrap_or(Value::Null); self.calls.borrow_mut().push((method.into(), url.into(), b.clone()));
            let path = url.trim_start_matches(API);
            Ok(match (method, path) {
                ("POST", p) if p.ends_with("/git/blobs") => { use base64::Engine; let bytes = base64::engine::general_purpose::STANDARD.decode(b["content"].as_str().unwrap()).unwrap(); let sha = blob_sha(&bytes); self.blobs.borrow_mut().insert(sha.clone(), bytes); (201, json!({ "sha": sha })) }
                ("GET", p) if p.contains("/git/blobs/") => { use base64::Engine; if let Some(f) = self.during.borrow_mut().take() { f(); } let sha = p.rsplit('/').next().unwrap(); match self.blobs.borrow().get(sha) {
                    // (github sends a blob's base64 in lines)
                    Some(b) => { let t = base64::engine::general_purpose::STANDARD.encode(b); let lined: Vec<String> = t.as_bytes().chunks(60).map(|c| String::from_utf8_lossy(c).into_owned()).collect(); (200, json!({ "content": lined.join("\n"), "encoding": "base64" })) }
                    None => (404, json!({ "message": "Not Found" })) } }
                // (the branch as it is now, or an older version's files)
                ("GET", p) if p.contains(&format!("/git/trees/{}?", self.head.borrow())) => (200, json!({ "tree": *self.at_head.borrow(), "truncated": false })),
                ("GET", p) if p.contains("/git/trees/") => (200, json!({ "tree": *self.tree.borrow(), "truncated": false })),
                ("GET", p) if p.contains("/git/ref/heads/") => (200, json!({ "object": { "sha": *self.head.borrow() } })),
                ("GET", p) if p.contains("/git/commits/") => (200, json!({ "tree": { "sha": "tree-of-".to_string() + p.rsplit('/').next().unwrap() } })),
                ("POST", p) if p.ends_with("/git/trees") => (201, json!({ "sha": "newtree" })),
                ("POST", p) if p.ends_with("/git/commits") => (201, json!({ "sha": format!("c-on-{}", b["parents"][0].as_str().unwrap()) })),
                ("PATCH", p) if p.contains("/git/refs/heads/") => {
                    if !*self.moved_once.borrow() { *self.moved_once.borrow_mut() = true; *self.head.borrow_mut() = "theirs".into(); (422, json!({ "message": "Update is not a fast forward" })) }
                    else { *self.head.borrow_mut() = b["sha"].as_str().unwrap().into(); (200, json!({})) }
                }
                ("GET", "/repos/me/mario") => (200, json!({ "owner": { "login": "me" }, "name": "mario", "default_branch": "main", "private": true })),
                _ => (404, json!({ "message": "Not Found" })),
            })
        }
    }

    #[test]
    fn a_sync_sends_what_changed_on_top_of_the_branch_as_it_is() {
        let _one = STORE.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("peptide-gh-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir); std::fs::create_dir_all(dir.join("library")).unwrap();
        std::fs::write(dir.join("mario.fraytools"), "{}").unwrap();
        std::fs::write(dir.join("library/mario.entity"), "{\"a\":1}").unwrap();
        std::fs::write(dir.join("library/art.psd"), "big").unwrap();
        std::fs::write(dir.join(".gitignore"), "*.psd\n").unwrap();
        std::fs::write(dir.join(".DS_Store"), "x").unwrap();
        std::fs::write(dir.join("peptide.json"), "{\"native\":\"fraymakers\"}").unwrap();
        let had = store();
        set_link(&dir, Some(json!({ "owner": "me", "repo": "mario", "branch": "main", "private": true }))).unwrap();
        assert_eq!(link(&dir).unwrap()["repo"], "mario");
        assert_eq!(std::fs::read_to_string(dir.join("peptide.json")).unwrap(), "{\"native\":\"fraymakers\"}", "nothing is written into the project");
        let _ = std::fs::remove_file(state_path(&dir));
        let gh = Fake::new();
        let made = sync(&gh, &dir).unwrap().unwrap();
        // the branch moved once while it was sent: made again on top of the commit that got there first
        assert_eq!(made["sha"], "c-on-theirs");
        let calls = gh.calls.borrow();
        let blobs = calls.iter().filter(|c| c.1.ends_with("/git/blobs")).count();
        assert_eq!(blobs, 4, "the project's files but the ignored ones: .gitignore, the entity, peptide.json, the project file");
        let trees: Vec<&Value> = calls.iter().filter(|c| c.1.ends_with("/git/trees")).map(|c| &c.2).collect();
        assert_eq!(trees.last().unwrap()["base_tree"], "tree-of-theirs", "what github has now is built on, so other changes there stay");
        drop(calls);
        // nothing changed: nothing sent. one file changed and one gone: those alone
        assert!(sync(&gh, &dir).unwrap().is_none());
        std::fs::write(dir.join("library/mario.entity"), "{\"a\":2}").unwrap();
        std::fs::remove_file(dir.join("peptide.json")).unwrap();
        gh.calls.borrow_mut().clear();
        sync(&gh, &dir).unwrap().unwrap();
        let calls = gh.calls.borrow();
        assert_eq!(calls.iter().filter(|c| c.1.ends_with("/git/blobs")).count(), 1);
        let tree = &calls.iter().find(|c| c.1.ends_with("/git/trees")).unwrap().2;
        assert_eq!(tree["tree"].as_array().unwrap().len(), 2);
        assert!(tree["tree"].as_array().unwrap().iter().any(|e| e["path"] == "peptide.json" && e["sha"].is_null()));
        assert_eq!(calls.iter().find(|c| c.1.ends_with("/git/commits")).unwrap().2["message"], "update mario.entity; remove peptide.json");
        drop(calls);
        // the project's own sync switch wins over the default, and going back to the default drops it
        set_sync(&dir, Some(false)).unwrap();
        assert!(!syncs(&dir));
        set_sync(&dir, Some(true)).unwrap();
        assert!(syncs(&dir));
        set_sync(&dir, None).unwrap();
        assert!(link(&dir).unwrap().get("sync").is_none());
        assert_eq!(syncs(&dir), prefs()["sync"].as_bool() != Some(false));
        let _ = std::fs::remove_file(state_path(&dir));
        set_link(&dir, None).unwrap();
        assert_eq!(store()["projects"], had["projects"], "the test leaves the app's own links as they were");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_repository_already_there_is_linked_and_only_what_differs_moves() {
        let _one = STORE.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("peptide-gh-adopt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir); std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("same.txt"), "hello\n").unwrap();
        std::fs::write(dir.join("mine.txt"), "changed here").unwrap();
        let had = store();
        let gh = Fake::new();
        gh.blobs.borrow_mut().insert(blob_sha(b"only there"), b"only there".to_vec());
        *gh.at_head.borrow_mut() = json!([
            { "path": "same.txt", "type": "blob", "sha": blob_sha(b"hello\n") },
            { "path": "mine.txt", "type": "blob", "sha": blob_sha(b"as it was there") },
            { "path": "theirs.txt", "type": "blob", "sha": blob_sha(b"only there") },
        ]);
        let g = adopt(&gh, &dir, "me/mario").unwrap();
        assert_eq!((g["owner"].as_str(), g["repo"].as_str(), g["branch"].as_str()), (Some("me"), Some("mario"), Some("main")));
        gh.calls.borrow_mut().clear();
        *gh.moved_once.borrow_mut() = true;
        sync(&gh, &dir).unwrap().expect("what differs is sent");
        let calls = gh.calls.borrow();
        assert_eq!(calls.iter().filter(|c| c.1.ends_with("/git/blobs")).count(), 1, "the file that is the same is not sent again");
        let tree = &calls.iter().find(|c| c.0 == "POST" && c.1.ends_with("/git/trees")).unwrap().2["tree"];
        assert_eq!(tree.as_array().unwrap().iter().map(|e| e["path"].as_str().unwrap()).collect::<Vec<_>>(), ["mine.txt"], "this side's is sent where they differ");
        assert_eq!(std::fs::read_to_string(dir.join("theirs.txt")).unwrap(), "only there", "and what only the repository has is brought here");
        drop(calls);
        let _ = std::fs::remove_file(state_path(&dir));
        unlink(&dir).unwrap(); assert_eq!(store()["projects"], had["projects"]); let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_people_s_changes_are_put_together_and_what_both_changed_waits_to_be_chosen() {
        let _one = STORE.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("peptide-gh-two-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir); std::fs::create_dir_all(&dir).unwrap();
        let had = store();
        set_link(&dir, Some(json!({ "owner": "me", "repo": "mario", "branch": "main", "private": true }))).unwrap();
        let gh = Fake::new(); *gh.moved_once.borrow_mut() = true; *gh.head.borrow_mut() = "theirs".into();
        let keep = |b: &[u8]| { gh.blobs.borrow_mut().insert(blob_sha(b), b.to_vec()); blob_sha(b) };
        // where both were: a script, a picture, and three files only they go on to change
        let was: BTreeMap<String, String> = [("a.hx", &b"one\ntwo\nthree\n"[..]), ("b.png", &[0u8, 159][..]), ("c.txt", b"c"), ("e.txt", b"e")].into_iter().map(|(p, b)| (p.to_string(), keep(b))).collect();
        State { commit: Some("init".into()), files: was, ..State::default() }.keep(&dir).unwrap();
        std::fs::write(dir.join("a.hx"), "ONE\ntwo\nthree\n").unwrap();
        std::fs::write(dir.join("b.png"), [1u8, 159]).unwrap();
        std::fs::write(dir.join("c.txt"), "c").unwrap();
        std::fs::write(dir.join("e.txt"), "e").unwrap();
        *gh.at_head.borrow_mut() = json!([
            { "path": "a.hx", "type": "blob", "sha": keep(b"one\ntwo\nTHREE\n") },
            { "path": "b.png", "type": "blob", "sha": keep(&[2, 159]) },
            { "path": "c.txt", "type": "blob", "sha": keep(b"theirs") },
            { "path": "d.txt", "type": "blob", "sha": keep(b"new") },
        ]);
        let said = sync(&gh, &dir).unwrap().unwrap();
        assert_eq!((said["got"].as_u64(), said["waiting"].as_u64()), (Some(4), Some(1)), "the script put together, two files brought, one taken away; the picture waits");
        assert_eq!(std::fs::read_to_string(dir.join("a.hx")).unwrap(), "ONE\ntwo\nTHREE\n");
        assert_eq!(std::fs::read_to_string(dir.join("c.txt")).unwrap(), "theirs");
        assert_eq!(std::fs::read_to_string(dir.join("d.txt")).unwrap(), "new");
        assert!(!dir.join("e.txt").exists(), "what they took away is gone here, and kept in the trash");
        assert_eq!(std::fs::read(dir.join("b.png")).unwrap(), [1, 159], "what waits is not touched");
        let sent = |gh: &Fake| -> Vec<String> { gh.calls.borrow().iter().filter(|c| c.0 == "POST" && c.1.ends_with("/git/trees")).flat_map(|c| c.2["tree"].as_array().unwrap().iter().map(|e| e["path"].as_str().unwrap().to_string()).collect::<Vec<_>>()).collect() };
        assert_eq!(sent(&gh), ["a.hx"], "and is not sent over theirs");
        assert_eq!(status(std::slice::from_ref(&dir))["projects"][key(&dir)]["waiting"][0]["path"], "b.png");
        // nothing moves until it is chosen, and then it is theirs here, with this side's kept in the trash
        gh.calls.borrow_mut().clear();
        *gh.at_head.borrow_mut() = json!([{ "path": "a.hx", "type": "blob", "sha": blob_sha(b"ONE\ntwo\nTHREE\n") }, { "path": "b.png", "type": "blob", "sha": blob_sha(&[2, 159]) },
            { "path": "c.txt", "type": "blob", "sha": blob_sha(b"theirs") }, { "path": "d.txt", "type": "blob", "sha": blob_sha(b"new") }]);
        sync(&gh, &dir).unwrap();
        assert!(sent(&gh).is_empty());
        choose(&dir, "b.png", "b.png", true).unwrap();
        let said = sync(&gh, &dir).unwrap().unwrap();
        assert_eq!(said["waiting"], 0);
        assert_eq!(std::fs::read(dir.join("b.png")).unwrap(), [2, 159]);
        assert!(sent(&gh).is_empty(), "taking theirs sends nothing");
        let _ = std::fs::remove_file(state_path(&dir));
        set_link(&dir, None).unwrap();
        assert_eq!(store()["projects"], had["projects"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// a project last synced with `was` in it, whose repository now holds `theirs`
    fn synced(name: &str, was: &[(&str, &[u8])], theirs: &[(&str, &[u8])]) -> (PathBuf, Fake) {
        let dir = std::env::temp_dir().join(format!("peptide-gh-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir); std::fs::create_dir_all(&dir).unwrap();
        set_link(&dir, Some(json!({ "owner": "me", "repo": "mario", "branch": "main", "private": true }))).unwrap();
        let gh = Fake::new(); *gh.moved_once.borrow_mut() = true; *gh.head.borrow_mut() = "theirs".into();
        for (p, b) in was { let at = dir.join(p); std::fs::create_dir_all(at.parent().unwrap()).unwrap(); std::fs::write(at, b).unwrap(); }
        for (_, b) in was.iter().chain(theirs) { gh.blobs.borrow_mut().insert(blob_sha(b), b.to_vec()); }
        *gh.at_head.borrow_mut() = theirs.iter().map(|(p, b)| json!({ "path": p, "type": "blob", "sha": blob_sha(b) })).collect();
        State { commit: Some("init".into()), files: was.iter().map(|(p, b)| (p.to_string(), blob_sha(b))).collect(), ..State::default() }.keep(&dir).unwrap();
        (dir, gh)
    }
    /// each path put in a commit, and whether it was taken away there
    fn sent(gh: &Fake) -> Vec<(String, bool)> {
        gh.calls.borrow().iter().filter(|c| c.0 == "POST" && c.1.ends_with("/git/trees")).flat_map(|c| c.2["tree"].as_array().unwrap().iter().map(|e| (e["path"].as_str().unwrap().to_string(), e["sha"].is_null())).collect::<Vec<_>>()).collect()
    }
    /// what the project's trash holds, by where each file was
    fn trashed(dir: &Path) -> BTreeMap<String, Vec<u8>> {
        let mut out = BTreeMap::new();
        for bin in std::fs::read_dir(dir.join(".peptide-trash")).into_iter().flatten().flatten() {
            let mut all = Vec::new(); crate::trail_view::every_file(&bin.path(), &mut all);
            for f in all { out.insert(f.strip_prefix(bin.path()).unwrap().to_string_lossy().replace('\\', "/"), std::fs::read(&f).unwrap()); }
        }
        out
    }
    fn over(dir: &Path) { unlink(dir).unwrap(); let _ = std::fs::remove_dir_all(dir); }

    #[test]
    fn a_trail_only_updated_here_gives_way_to_a_collaborators() {
        let _one = STORE.lock().unwrap_or_else(|e| e.into_inner());
        let text = |p: &str| String::from_utf8_lossy(crate::plugins::file(p).unwrap()).replace("\r\n", "\n");
        let (old, new) = (text("trail/past/1/TrailController.hx"), text("trail/fraymakers/scripts/TrailController.hx"));
        // (they tuned a line the update brought, which both sides then changed since the last sync)
        let theirs = new.replace("fadeTurn, 0), ", "fadeTurn, 9), ");
        assert_ne!(theirs, new);
        let at = "library/scripts/TrailController.hx";
        let (dir, gh) = synced("trail", &[(at, old.as_bytes())], &[(at, theirs.as_bytes())]);
        assert_eq!(crate::trail_update::update(&dir), Ok(true));
        let said = sync(&gh, &dir).unwrap().unwrap();
        assert_eq!(said["waiting"].as_u64().unwrap_or(0), 0);
        assert_eq!(std::fs::read_to_string(dir.join(at)).unwrap(), theirs);
        // (all that goes up is what the update added: the texture that came with it)
        assert!(sent(&gh).iter().all(|(p, gone)| p.contains("/trail_fire") && !gone));
        over(&dir);
        // (tuned here as well, on the same line, it is asked about as any change of both is)
        let (dir, gh) = synced("trail", &[(at, old.as_bytes())], &[(at, theirs.as_bytes())]);
        std::fs::write(dir.join(at), new.replace("fadeTurn, 0), ", "fadeTurn, 5), ")).unwrap();
        assert_eq!(sync(&gh, &dir).unwrap().unwrap()["waiting"].as_u64(), Some(1));
        over(&dir);
    }

    #[test]
    fn a_file_saved_while_a_sync_downloads_is_not_written_over() {
        let _one = STORE.lock().unwrap_or_else(|e| e.into_inner());
        let (dir, gh) = synced("saved", &[("a.png", &[0, 159])], &[("a.png", &[9, 159]), ("b.txt", b"new")]);
        let at = dir.join("a.png");
        *gh.during.borrow_mut() = Some(Box::new(move || std::fs::write(at, [5u8, 159]).unwrap()));
        let said = sync(&gh, &dir).unwrap().unwrap();
        assert_eq!(std::fs::read(dir.join("a.png")).unwrap(), [5, 159], "what was saved meanwhile stays, and is asked about");
        assert_eq!((said["waiting"].as_u64(), said["got"].as_u64(), said["paths"].clone()), (Some(1), Some(1), json!(["b.txt"])));
        over(&dir);
    }

    #[test]
    fn a_folder_that_cannot_be_read_or_has_lost_its_project_sends_nothing() {
        let _one = STORE.lock().unwrap_or_else(|e| e.into_inner());
        let was: [(&str, &[u8]); 5] = [("m.fraytools", b"{}"), ("library/a.hx", b"a"), ("library/b.hx", b"b"), ("library/c.hx", b"c"), ("library/d.hx", b"d")];
        let (dir, gh) = synced("gone", &was, &was);
        // (moved within the project, everything is still there)
        std::fs::rename(dir.join("library"), dir.join("moved")).unwrap();
        assert!(sync(&gh, &dir).is_ok());
        gh.calls.borrow_mut().clear();
        std::fs::remove_dir_all(dir.join("moved")).unwrap();
        assert!(sync(&gh, &dir).unwrap_err().contains("most of the project's files"));
        // (deleted in the editor, they are in the trash: that is sent)
        std::fs::create_dir_all(dir.join(".peptide-trash/1.000")).unwrap();
        for d in ["library", "moved"] { std::fs::create_dir_all(dir.join(".peptide-trash/1.000").join(d)).unwrap(); for f in ["a.hx", "b.hx", "c.hx", "d.hx"] { std::fs::write(dir.join(".peptide-trash/1.000").join(d).join(f), "").unwrap(); } }
        assert!(sync(&gh, &dir).is_ok());
        assert_eq!(sent(&gh).iter().filter(|s| s.1).count(), 4);
        over(&dir);
        let (dir, gh) = synced("gone", &was, &was);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let lock = |mode| std::fs::set_permissions(dir.join("library"), std::fs::Permissions::from_mode(mode)).unwrap();
            lock(0o000); let said = sync(&gh, &dir); lock(0o755);
            assert!(said.unwrap_err().contains("could not be read"));
            assert_eq!(status(std::slice::from_ref(&dir))["projects"][key(&dir)]["unsent"], 0);
        }
        std::fs::remove_file(dir.join("m.fraytools")).unwrap();
        assert!(sync(&gh, &dir).unwrap_err().contains("project file"));
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(sync(&gh, &dir).unwrap_err().contains("could not be read"));
        assert!(sent(&gh).is_empty());
        assert!(status(std::slice::from_ref(&dir))["projects"][key(&dir)]["unsent"].is_null());
        over(&dir);
    }

    #[test]
    fn a_file_ignored_or_too_big_is_not_taken_off_github() {
        let _one = STORE.lock().unwrap_or_else(|e| e.into_inner());
        let was: [(&str, &[u8]); 3] = [("art.psd", b"art"), ("s.wav", b"wav"), ("a.txt", b"a")];
        let (dir, gh) = synced("left", &was, &was);
        std::fs::write(dir.join(".gitignore"), "*.psd\n").unwrap();
        std::fs::File::options().write(true).open(dir.join("s.wav")).unwrap().set_len(MAX_FILE + 1).unwrap();
        let said = sync(&gh, &dir).unwrap().unwrap();
        assert_eq!(sent(&gh), [(".gitignore".to_string(), false)]);
        assert_eq!(said["big"], json!(["s.wav"]));
        gh.calls.borrow_mut().clear();
        assert_eq!(sync(&gh, &dir).unwrap().unwrap()["big"], json!(["s.wav"]));
        assert!(sent(&gh).is_empty());
        let shown = status(std::slice::from_ref(&dir))["projects"][key(&dir)].clone();
        assert_eq!((shown["unsent"].clone(), shown["big"].clone()), (json!(1), json!(["s.wav"])));
        // (ignored no more: what github has of it is read again, and not sent over)
        std::fs::write(dir.join(".gitignore"), "").unwrap(); std::fs::write(dir.join("art.psd"), [1u8, 159]).unwrap();
        gh.blobs.borrow_mut().insert(blob_sha(&[2, 159]), vec![2, 159]);
        gh.at_head.borrow_mut()[0]["sha"] = json!(blob_sha(&[2, 159]));
        gh.at_head.borrow_mut().as_array_mut().unwrap().push(json!({ "path": ".gitignore", "type": "blob", "sha": blob_sha(b"*.psd\n") }));
        assert_eq!(sync(&gh, &dir).unwrap().unwrap()["waiting"], 1);
        over(&dir);
        // (and the same where it was their ignore list that let it in)
        let (dir, gh) = synced("left", &[(".gitignore", b"*.psd\n")], &[(".gitignore", b"# none\n"), ("art.psd", &[2, 159])]);
        std::fs::write(dir.join("art.psd"), [1u8, 159]).unwrap();
        for _ in 0..2 { sync(&gh, &dir).unwrap(); }
        assert!(sent(&gh).is_empty(), "theirs is not sent over");
        assert!(State::read(&dir).waiting.contains_key("art.psd"));
        over(&dir);
    }

    #[test]
    fn a_name_changed_by_capitals_alone_keeps_the_file() {
        let _one = STORE.lock().unwrap_or_else(|e| e.into_inner());
        let names = |dir: &Path| -> Vec<String> { let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.starts_with('.')).collect(); v.sort(); v };
        for (from, to) in [("luigi.hx", "Luigi.hx"), ("Luigi.hx", "luigi.hx")] {
            let (dir, gh) = synced("caps", &[(from, b"one")], &[(to, b"one")]);
            sync(&gh, &dir).unwrap();
            assert_eq!(names(&dir), [to]);
            gh.calls.borrow_mut().clear();
            assert!(sync(&gh, &dir).unwrap().is_none());
            // and a restore of the version before it
            *gh.tree.borrow_mut() = json!([{ "path": from, "type": "blob", "sha": blob_sha(b"one") }]);
            restore(&gh, &dir, "abcdef1", None).unwrap();
            assert_eq!(names(&dir), [from]);
            over(&dir);
            // edited here while it was renamed there: asked about once, and nothing is written over
            let (dir, gh) = synced("caps", &[(from, b"one")], &[(to, b"one")]);
            std::fs::write(dir.join(from), "edited").unwrap();
            assert_eq!(sync(&gh, &dir).unwrap().unwrap()["waiting"], 1);
            assert_eq!((names(&dir), std::fs::read_to_string(dir.join(from)).unwrap()), (vec![from.to_string()], "edited".to_string()));
            choose(&dir, from, from, true).unwrap(); sync(&gh, &dir).unwrap();
            assert_eq!((names(&dir), std::fs::read_to_string(dir.join(to)).unwrap()), (vec![to.to_string()], "one".to_string()));
            assert!(trashed(&dir).values().any(|b| b == b"edited"));
            over(&dir);
        }
        // made on both sides, spelled apart
        let (dir, gh) = synced("caps", &[("a.txt", b"a")], &[("a.txt", b"a"), ("Luigi.hx", b"theirs")]);
        std::fs::write(dir.join("luigi.hx"), "mine").unwrap();
        assert_eq!(sync(&gh, &dir).unwrap().unwrap()["waiting"], 1);
        assert_eq!(std::fs::read_to_string(dir.join("luigi.hx")).unwrap(), "mine");
        over(&dir);
    }

    #[test]
    fn a_file_and_its_meta_are_chosen_together() {
        let _one = STORE.lock().unwrap_or_else(|e| e.into_inner());
        let was: [(&str, &[u8]); 3] = [("hat.png", &[0, 159]), ("hat.png.meta", b"{}"), ("a.txt", b"a")];
        for theirs in [false, true] {
            let (dir, gh) = synced("meta", &was, &was[2..]);
            std::fs::write(dir.join("hat.png"), [1u8, 159]).unwrap();
            assert_eq!(sync(&gh, &dir).unwrap().unwrap()["waiting"], 1);
            assert!(dir.join("hat.png.meta").exists(), "its .meta waits with it");
            assert_eq!(status(std::slice::from_ref(&dir))["projects"][key(&dir)]["waiting"], json!([{ "path": "hat.png", "left": ["hat.png"] }]));
            choose(&dir, "hat.png", "hat.png", theirs).unwrap(); sync(&gh, &dir).unwrap();
            assert_eq!((dir.join("hat.png").exists(), dir.join("hat.png.meta").exists()), (!theirs, !theirs));
            assert_eq!(sent(&gh), if theirs { vec![] } else { vec![("hat.png".to_string(), false), ("hat.png.meta".to_string(), false)] });
            assert_eq!(trashed(&dir).get("hat.png"), theirs.then(|| vec![1u8, 159]).as_ref());
            over(&dir);
        }
    }

    #[test]
    fn a_sync_that_cannot_keep_what_it_replaces_touches_nothing() {
        let _one = STORE.lock().unwrap_or_else(|e| e.into_inner());
        let (dir, gh) = synced("full", &[("a.txt", b"a"), ("b.hx", b"1\n2\n3\n")], &[("a.txt", b"theirs"), ("b.hx", b"1\n2\nTHREE\n")]);
        std::fs::write(dir.join("b.hx"), "ONE\n2\n3\n").unwrap();
        std::fs::write(dir.join(".peptide-trash"), "").unwrap();
        assert!(sync(&gh, &dir).is_err());
        assert_eq!((std::fs::read_to_string(dir.join("a.txt")).unwrap(), std::fs::read_to_string(dir.join("b.hx")).unwrap()), ("a".to_string(), "ONE\n2\n3\n".to_string()));
        std::fs::remove_file(dir.join(".peptide-trash")).unwrap();
        sync(&gh, &dir).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("b.hx")).unwrap(), "ONE\n2\nTHREE\n");
        assert_eq!(trashed(&dir)["b.hx"], b"ONE\n2\n3\n");
        over(&dir);
    }

    #[test]
    fn a_restore_keeps_what_was_not_sent() {
        let _one = STORE.lock().unwrap_or_else(|e| e.into_inner());
        let (dir, gh) = synced("unsent", &[("hat.png", &[0, 159]), ("a.txt", b"a")], &[("hat.png", &[2, 159]), ("a.txt", b"a")]);
        std::fs::write(dir.join("hat.png"), [1u8, 159]).unwrap();
        std::fs::write(dir.join(".gitignore"), "*.psd\n").unwrap(); std::fs::write(dir.join("art.psd"), "mine").unwrap();
        gh.blobs.borrow_mut().insert(blob_sha(b"old art"), b"old art".to_vec());
        *gh.tree.borrow_mut() = json!([{ "path": "hat.png", "type": "blob", "sha": blob_sha(&[0, 159]) }, { "path": "a.txt", "type": "blob", "sha": blob_sha(b"a") }, { "path": "art.psd", "type": "blob", "sha": blob_sha(b"old art") }]);
        restore(&gh, &dir, "abcdef1", None).unwrap();
        assert_eq!(std::fs::read(dir.join("hat.png")).unwrap(), [0, 159]);
        assert_eq!(trashed(&dir)["hat.png"], [1, 159], "it waited for a choice, so it was on github nowhere");
        assert_eq!(std::fs::read_to_string(dir.join("art.psd")).unwrap(), "mine", "what is ignored is left alone");
        assert!(State::read(&dir).waiting.is_empty(), "and nothing is asked about any more");
        assert!(sent(&gh).contains(&("hat.png".to_string(), false)), "the version restored goes over theirs");
        over(&dir);
    }

    #[test]
    fn a_restore_leaves_a_file_too_big_to_send_where_it_is() {
        let _one = STORE.lock().unwrap_or_else(|e| e.into_inner());
        let (dir, gh) = synced("big", &[("a.txt", b"a")], &[("a.txt", b"a")]);
        for f in ["s.wav", "since.txt"] { std::fs::write(dir.join(f), "mine").unwrap(); }
        std::fs::File::options().write(true).open(dir.join("s.wav")).unwrap().set_len(MAX_FILE + 1).unwrap();
        *gh.tree.borrow_mut() = json!([{ "path": "a.txt", "type": "blob", "sha": blob_sha(b"a") }]);
        assert_eq!(restore(&gh, &dir, "abcdef1", None).unwrap()["trashed"], 1);
        assert!(dir.join("s.wav").is_file() && !dir.join("since.txt").exists());
        over(&dir);
    }

    #[test]
    fn a_project_file_restored_from_before_it_held_notes_keeps_them() {
        let _one = STORE.lock().unwrap_or_else(|e| e.into_inner());
        let now = json!({ "version": 2, "pluginMetadata": { crate::native_project::NOTES: { "native": "ssf2" } } }).to_string();
        let (dir, gh) = synced("notes", &[("m.fraytools", now.as_bytes())], &[("m.fraytools", now.as_bytes())]);
        gh.blobs.borrow_mut().insert(blob_sha(b"{\"version\":1}"), b"{\"version\":1}".to_vec());
        *gh.tree.borrow_mut() = json!([{ "path": "m.fraytools", "type": "blob", "sha": blob_sha(b"{\"version\":1}") }]);
        restore(&gh, &dir, "abcdef1", Some("m.fraytools")).unwrap();
        let got: Value = serde_json::from_slice(&std::fs::read(dir.join("m.fraytools")).unwrap()).unwrap();
        assert_eq!((got["version"].clone(), crate::native_project::native_of(&dir)), (json!(1), crate::native_project::Native::Ssf2));
        over(&dir);
    }

    #[test]
    fn a_restore_does_not_touch_a_project_put_in_the_folder_meanwhile() {
        let _one = STORE.lock().unwrap_or_else(|e| e.into_inner());
        let (dir, gh) = synced("replaced", &[("a.txt", b"a")], &[("a.txt", b"a")]);
        gh.blobs.borrow_mut().insert(blob_sha(b"old"), b"old".to_vec());
        *gh.tree.borrow_mut() = json!([{ "path": "a.txt", "type": "blob", "sha": blob_sha(b"old") }]);
        let at = dir.clone();
        *gh.during.borrow_mut() = Some(Box::new(move || { std::fs::write(at.join("a.txt"), "another project").unwrap(); unlink(&at).unwrap(); }));
        assert!(restore(&gh, &dir, "abcdef1", None).is_err());
        assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "another project");
        over(&dir);
    }

    #[test]
    fn a_store_cut_short_is_said_and_kept() {
        let _one = STORE.lock().unwrap_or_else(|e| e.into_inner());
        let path = store_path().unwrap();
        let had = store();
        write_private(&path, b"{\"projects\":{\"/a").unwrap();
        #[cfg(unix)]
        { use std::os::unix::fs::PermissionsExt; assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600); }
        assert!(store_file().unwrap_err().contains("could not be read"));
        set_link(Path::new("/b"), Some(json!({ "owner": "me" }))).unwrap();
        assert_eq!(std::fs::read(path.with_extension("unread.json")).unwrap(), b"{\"projects\":{\"/a");
        assert_eq!(link(Path::new("/b")).unwrap()["owner"], "me");
        change_store(|v| *v = had).unwrap();
        // (one that cannot take the place of the other leaves it as it was)
        assert!(std::fs::read_dir(path.parent().unwrap()).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().ends_with(".tmp")));
    }

    #[test]
    fn a_repository_is_brought_into_a_new_folder_and_kept_there() {
        let _one = STORE.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("peptide-gh-fetch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let had = store();
        let gh = Fake::new();
        let keep = |b: &[u8]| { gh.blobs.borrow_mut().insert(blob_sha(b), b.to_vec()); blob_sha(b) };
        *gh.at_head.borrow_mut() = json!([{ "path": "mario.fraytools", "type": "blob", "sha": keep(b"{}") }, { "path": "library/a.entity", "type": "blob", "sha": keep(b"{\"a\":1}") },
            { "path": "../out.txt", "type": "blob", "sha": keep(b"x") }, { "path": "build/mario.fra", "type": "blob", "sha": keep(b"y") }]);
        let got = fetch(&gh, "me/mario", &dir, |_, _| {}).unwrap();
        assert_eq!(got["project"], dir.join("mario.fraytools").to_string_lossy().as_ref());
        assert_eq!(std::fs::read_to_string(dir.join("library/a.entity")).unwrap(), "{\"a\":1}");
        assert!(!dir.join("build").exists() && !dir.parent().unwrap().join("out.txt").exists(), "a built package and a path that leaves the folder are not written");
        assert_eq!(link(&dir).unwrap()["repo"], "mario");
        gh.calls.borrow_mut().clear();
        assert!(sync(&gh, &dir).unwrap().is_none(), "what was just brought is in sync");
        assert!(fetch(&gh, "me/mario", &dir, |_, _| {}).is_err(), "a folder with files in it is left alone");
        let _ = std::fs::remove_file(state_path(&dir));
        set_link(&dir, None).unwrap();
        assert_eq!(store()["projects"], had["projects"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_animation_is_changed_by_what_it_shows_and_not_by_its_ids() {
        let entity = |sym_x: f64, anim: &str, ids: &str| json!({
            "animations": [{ "$id": format!("a{ids}"), "name": anim, "layers": [format!("l{ids}")] }, { "$id": "a9", "name": "idle", "layers": [] }],
            "layers": [{ "$id": format!("l{ids}"), "name": "hitbox0", "type": "COLLISION_BOX", "keyframes": [format!("k{ids}")] }],
            "keyframes": [{ "$id": format!("k{ids}"), "length": 3, "symbol": format!("s{ids}") }],
            "symbols": [{ "$id": format!("s{ids}"), "x": sym_x, "y": 0 }],
        });
        let same = animation_changes(Some(&entity(1.0, "jab", "1")), Some(&entity(1.0, "jab", "2")));
        assert_eq!(same, json!({ "added": [], "removed": [], "changed": [] }), "new ids for the same content change nothing");
        let moved = animation_changes(Some(&entity(1.0, "jab", "1")), Some(&entity(4.0, "jab", "1")));
        assert_eq!(moved["changed"], json!(["jab"]), "a box moved in a keyframe's symbol changes its animation");
        let renamed = animation_changes(Some(&entity(1.0, "jab", "1")), Some(&entity(1.0, "jab2", "1")));
        assert_eq!((renamed["added"].clone(), renamed["removed"].clone()), (json!(["jab2"]), json!(["jab"])));
        assert_eq!(animation_changes(None, Some(&entity(1.0, "jab", "1")))["added"], json!(["idle", "jab"]), "a new entity's animations are all new");
    }

    #[test]
    fn a_restore_keeps_what_there_is_now_first_and_puts_back_the_version() {
        let _one = STORE.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("peptide-gh-restore-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir); std::fs::create_dir_all(dir.join("library/scripts")).unwrap();
        std::fs::write(dir.join("library/mario.entity"), "now").unwrap();
        std::fs::write(dir.join("library/scripts/new.hx"), "added since").unwrap();
        let had = store();
        set_link(&dir, Some(json!({ "owner": "me", "repo": "mario", "branch": "main", "private": true }))).unwrap();
        let _ = std::fs::remove_file(state_path(&dir));
        let gh = Fake::new();
        *gh.moved_once.borrow_mut() = true;
        let (was, gone) = (b"then".to_vec(), b"was there".to_vec());
        gh.blobs.borrow_mut().insert(blob_sha(&was), was.clone());
        gh.blobs.borrow_mut().insert(blob_sha(&gone), gone.clone());
        *gh.tree.borrow_mut() = json!([
            { "path": "library", "type": "tree", "sha": "t" },
            { "path": "library/mario.entity", "type": "blob", "sha": blob_sha(&was) },
            { "path": "library/old.hx", "type": "blob", "sha": blob_sha(&gone) },
            { "path": "../outside.txt", "type": "blob", "sha": blob_sha(&gone) },
            { "path": "foo\\..\\..\\outside_win.txt", "type": "blob", "sha": blob_sha(&gone) },
        ]);
        // one file alone: only it comes back, and nothing else is touched
        let one = restore(&gh, &dir, "abcdef123", Some("library/old.hx")).unwrap();
        assert_eq!(one["files"], 1);
        assert_eq!(std::fs::read(dir.join("library/old.hx")).unwrap(), gone);
        assert_eq!(std::fs::read_to_string(dir.join("library/mario.entity")).unwrap(), "now");
        // what there was before went up first, as a version of its own
        let msgs: Vec<String> = gh.calls.borrow().iter().filter(|c| c.1.ends_with("/git/commits") && c.0 == "POST").map(|c| c.2["message"].as_str().unwrap().to_string()).collect();
        assert_eq!(msgs.first().map(String::as_str), Some("update mario.entity, new.hx"));
        assert_eq!(msgs.last().map(String::as_str), Some("restore old.hx from abcdef1"));
        // the whole version: its files back as they were, a file it did not have moved aside, never a path outside
        let all = restore(&gh, &dir, "abcdef123", None).unwrap();
        assert_eq!((all["files"].clone(), all["trashed"].clone()), (json!(1), json!(1)));
        assert_eq!(std::fs::read(dir.join("library/mario.entity")).unwrap(), was);
        assert!(!dir.join("library/scripts/new.hx").exists());
        let bin = std::fs::read_dir(dir.join(".peptide-trash")).unwrap().flatten().next().unwrap().path();
        assert_eq!(std::fs::read_to_string(bin.join("library/scripts/new.hx")).unwrap(), "added since");
        assert!(!dir.parent().unwrap().join("outside.txt").exists());
        assert!(!dir.parent().unwrap().join("outside_win.txt").exists());
        assert!(!dir.join("foo").exists());
        let _ = std::fs::remove_file(state_path(&dir));
        set_link(&dir, None).unwrap();
        assert_eq!(store()["projects"], had["projects"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn oauth_token_uses_keychain_and_migrates_legacy_plaintext_when_available() {
        let dir = std::env::temp_dir().join(format!("peptide-gh-keychain-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let auth = dir.join("github.json");
        let meta = json!({ "login": "octocat", "name": "The Octocat", "avatar": "https://example.com/a.png" });
        let vault = std::cell::RefCell::new(None::<String>);

        // when keychain works, github.json omits plaintext token
        persist_account_with(&auth, &meta, "gho_secret_token", |t| {
            *vault.borrow_mut() = Some(t.to_string());
            Ok(())
        }).unwrap();
        let stored_text = std::fs::read_to_string(&auth).unwrap();
        assert!(!stored_text.contains("gho_secret_token"), "token must not be on disk when keychain stores it");
        let stored: Value = serde_json::from_str(&stored_text).unwrap();
        assert_eq!(stored["keychain"], json!(true));
        let got = resolve_token_with(&auth, |_| Ok(()), || vault.borrow().clone().ok_or_else(|| "missing".into()));
        assert_eq!(got, Some(("gho_secret_token".to_string(), "octocat".to_string())));

        // legacy plaintext token migrates cleanly once keychain is available
        std::fs::write(&auth, json!({ "token": "gho_legacy", "login": "octocat" }).to_string()).unwrap();
        *vault.borrow_mut() = None;
        let migrated = resolve_token_with(
            &auth,
            |t| { *vault.borrow_mut() = Some(t.to_string()); Ok(()) },
            || Err("should not read before returning legacy token".into()),
        );
        assert_eq!(migrated, Some(("gho_legacy".to_string(), "octocat".to_string())));
        assert_eq!(vault.borrow().as_deref(), Some("gho_legacy"));
        let post = std::fs::read_to_string(&auth).unwrap();
        assert!(!post.contains("gho_legacy"));

        // when keychain fails, falls back to private github.json storage
        persist_account_with(&auth, &meta, "gho_fallback", |_| Err("unavailable".into())).unwrap();
        let fb = resolve_token_with(&auth, |_| Err("unavailable".into()), || Err("unavailable".into()));
        assert_eq!(fb, Some(("gho_fallback".to_string(), "octocat".to_string())));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
