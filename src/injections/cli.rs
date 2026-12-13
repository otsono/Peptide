//! `peptide injection ...` on the command line.

use std::path::PathBuf;

use super::registry::copy_dir;
use super::manifest::{find, plain_description, too_old_for, OnlineSafe};
use super::{engine_name, fetch_index, index_url, injections_dir, install_listed, installed, read, remove};

const USAGE: &str = "peptide injection — injections: scripts a launch can run inside the game\n\n\
\x20 peptide injection list                 the installed injections\n\
\x20 peptide injection show <id>            one injection: what it says about itself and what it hooks\n\
\x20 peptide injection install <folder>     copy an injection folder into the injections folder\n\
\x20 peptide injection remove <id>          delete an installed injection\n\
\x20 peptide injection browse               what the registry lists\n\
\x20 peptide injection get <id>             download one from the registry and install it\n\
\x20 peptide injection dir                  where the injections folder is\n\n\
run them with `peptide session --inject <id>[,<id>…]` (or `peptide ssf2 session --inject …`).\n";

pub fn cmd(args: &[String]) -> anyhow::Result<()> {
    match args.first().map(String::as_str) {
        Some("dir") => println!("{}", injections_dir().display()),
        Some("list") => {
            let all = installed();
            if all.is_empty() {
                println!("no injections installed in {}", injections_dir().display());
            }
            for s in all {
                let games: Vec<&str> = s.engines.iter().map(|e| engine_name(e)).collect();
                println!("{:<24} {:<8} {:<14} {:<16} {:<18} {}{}{}",
                    s.id, s.version, s.category, s.author, games.join("+"),
                    if s.built_in { "[built in] " } else { "" },
                    match s.online_safe { OnlineSafe::Yes => "", OnlineSafe::Fallback => "[online with others who have it] ", OnlineSafe::No => "[not safe online] " }, plain_description(&s.description));
            }
        }
        Some("show") => {
            let id = args.get(1).ok_or_else(|| anyhow::anyhow!("usage: peptide injection show <id>"))?;
            let s = find(id).map_err(|e| anyhow::anyhow!("{id}: {e}"))?;
            let games: Vec<&str> = s.engines.iter().map(|e| engine_name(e)).collect();
            println!("{} ({}) {}\nby {}, in {}\n{}\nruns on: {}\nsafe online: {}", s.name, s.id, s.version,
                if s.author.is_empty() { "nobody named" } else { &s.author }, s.category, plain_description(&s.description),
                games.join(", "), match s.online_safe { OnlineSafe::Yes => "yes", OnlineSafe::Fallback => "yes, and it only works when every player has it", OnlineSafe::No => "no: every player needs it, matchmaking is off" });
            for (name, text) in &s.scripts {
                println!("script: {name} ({} lines)", text.lines().count());
            }
            for engine in &s.engines {
                for row in s.hooks.get(engine).and_then(|x| x.as_array()).cloned().unwrap_or_default() {
                    println!("hook on {engine}: {row}");
                }
            }
        }
        Some("install") => {
            let folder = args.get(1).ok_or_else(|| anyhow::anyhow!("usage: peptide injection install <folder>"))?;
            let from = PathBuf::from(folder);
            let s = read(&from).map_err(|e| anyhow::anyhow!("{}: {e}", from.display()))?;
            if let Some(why) = too_old_for(&s.needs_peptide) {
                anyhow::bail!("{} {why}", s.id);
            }
            let to = injections_dir().join(&s.id);
            if to.exists() {
                std::fs::remove_dir_all(&to)?;
            }
            copy_dir(&from, &to)?;
            println!("installed {} {} to {}", s.id, s.version, to.display());
        }
        Some("remove") => {
            let id = args.get(1).ok_or_else(|| anyhow::anyhow!("usage: peptide injection remove <id>"))?;
            remove(id).map_err(|e| anyhow::anyhow!("{e}"))?;
            println!("removed {id}");
        }
        Some("browse") => {
            let listed = fetch_index().map_err(|e| anyhow::anyhow!("{e}"))?;
            if listed.is_empty() {
                println!("the registry at {} lists nothing", index_url());
            }
            for l in listed {
                let games: Vec<&str> = l.engines.iter().map(|e| engine_name(e)).collect();
                println!("{:<24} {:<8} {:<14} {:<16} {:<18} {}",
                    l.id, l.version, l.category, l.author, games.join("+"), plain_description(&l.description));
                if let Some((newest, needs)) = &l.held_back {
                    println!("{:<24} {newest} needs Peptide {needs} or newer", "");
                }
            }
        }
        Some("get") => {
            let id = args.get(1).ok_or_else(|| anyhow::anyhow!("usage: peptide injection get <id>"))?;
            let got = install_listed(id).map_err(|e| anyhow::anyhow!("{e}"))?;
            let folder = injections_dir().join(&got.id);
            println!("installed {} {} by {} to {}", got.id, got.version, got.author, folder.display());
        }
        _ => print!("{USAGE}"),
    }
    Ok(())
}
