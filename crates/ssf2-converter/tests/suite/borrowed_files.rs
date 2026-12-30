//! what a fighter fires that its own package does not carry is taken from a package handed to the
//! conversion, whatever that file is called; what no package has is reported, once

use crate::common::{self, Project};
use test_content::{Fighter, Move, Shot};

fn shot(name: &str, damage: u32) -> Shot {
    Shot { name: name.into(), frames: 2, class: None, stats: format!("width: 12, height: 12, time_max: 60, xspeed: 9, yspeed: 0, gravity: 0, attack_idle: {{ attackBoxes: {{ attackBox: {{ damage: {damage}, direction: 45, power: 40, kbConstant: 50 }} }} }}") }
}

/// fires a shot of `lender`'s, and one nobody has from two of its moves
fn borrower() -> Vec<u8> {
    Fighter::rival().edit(|f| {
        f.moves.truncate(1);
        f.moves.push(Move::new("b", 6).coded(1, "self.fireProjectile(\"lender_dart\", 20, -28);").coded(3, "self.fireProjectile(\"nobody_dart\", 20, -28);"));
        f.moves.push(Move::new("b_up", 6).coded(1, "self.fireProjectile(\"nobody_dart\", 20, -28);"));
    }).package()
}

fn lender() -> Vec<u8> {
    Fighter::rival().edit(|f| {
        (f.id, f.display) = ("lender".into(), "Lender".into());
        f.moves.retain(|m| m.label == "stand");
        f.shots = vec![shot("dart", 11), shot("spare", 12)];
    }).package()
}

fn shots(p: &Project) -> Vec<String> {
    p.json("rival/library/manifest.json")["content"].as_array().unwrap().iter().filter(|c| c["type"] == "projectile").map(|c| c["id"].as_str().unwrap().to_string()).collect()
}

#[test]
fn a_shot_is_borrowed_from_a_file_that_is_given() {
    let dir = tempfile::tempdir().unwrap();
    let file = test_content::write(dir.path(), "archive_7", &lender());
    let p = Project::convert(&[("rival", &borrower())], |o| o.packages = vec![file]);
    assert_eq!(shots(&p), ["lenderdartProjectile"], "the one it fires, and not the lender's other");
    let art = p.text("rival/library/entities/lenderdartProjectile.entity");
    assert!(art.contains("\"projectileIdle\"") && art.contains("\"IMAGE\"") && art.contains("\"HIT_BOX\""), "{art}");
    assert!(p.files.iter().any(|(k, b)| k.starts_with("rival/library/scripts/Projectile/") && k.ends_with("HitboxStats.hx") && String::from_utf8_lossy(b).contains("damage: 11,")), "with its own damage");
    assert_eq!(p.summary.missing.borrowed, ["nobodydartProjectile"]);
    assert!(p.summary.missing.costumes, "no costume table was given either");
}

#[test]
fn a_lender_converted_after_its_borrower_draws_with_its_own() {
    let lends = || Project::convert(&[("lender", &lender())], |_| {}).files;
    let dir = tempfile::tempdir().unwrap();
    let file = test_content::write(dir.path(), "archive_7", &lender());
    let first = std::thread::spawn(lends).join().unwrap();
    assert!(first.keys().any(|k| k.contains("dart")), "{:?}", first.keys());
    Project::convert(&[("rival", &borrower())], |o| o.packages = vec![file]);
    let after = lends();
    assert_eq!(first.keys().collect::<Vec<_>>(), after.keys().collect::<Vec<_>>());
    assert!(first == after, "written otherwise after it was borrowed from");
}

#[test]
fn what_no_file_has_is_reported_once() {
    let p = Project::convert(&[("rival", &borrower())], |_| {});
    assert!(shots(&p).is_empty(), "{:?}", shots(&p));
    let mut missing = p.summary.missing.borrowed.clone();
    missing.sort();
    assert_eq!(missing, ["lenderdartProjectile", "nobodydartProjectile"]);
    // (and the next conversion starts with none)
    let hero = Project::convert(&[("rival", &Fighter::rival().edit(|f| f.moves.truncate(1)).package()), ("misc", common::misc_package())], |_| {});
    assert!(hero.summary.missing.borrowed.is_empty() && !hero.summary.missing.costumes, "{:?}", hero.summary.missing);
}

/// a costume table with nothing for the fighter, or one that does not read, leaves its costumes a guess: said
#[test]
fn costumes_made_from_the_art_are_said() {
    let with = |table: &[u8]| Project::convert(&[("rival", &Fighter::rival().edit(|f| f.moves.truncate(1)).package()), ("misc", table)], |_| {}).summary;
    let guessed = |s: &ssf2_converter::ConversionSummary| s.warnings.iter().any(|w| w == "rival: its costumes aren't in the costume table found, so they were made from its art");
    let others: Vec<_> = test_content::costumes().into_iter().filter(|(who, _)| who != "rival").collect();
    let (all, lacks, broken) = (with(common::misc_package()), with(&test_content::misc(&others)), with(b"no table"));
    assert_eq!([&all, &lacks, &broken].map(|s| (guessed(s), s.missing.costumes)), [(false, false), (true, false), (false, true)]);
}
