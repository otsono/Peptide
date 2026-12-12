//! What a fighter borrows from another fighter's file is found in a file handed to the conversion,
//! and what is found nowhere is reported as missing. Skips cleanly without the corpus.

mod common;

use ssf2_converter::shared_packages as shared;

#[test]
fn a_picked_file_answers_what_is_borrowed_and_the_rest_is_missing() {
    let mario = common::ssf("mario");
    if !common::present(&mario) { return; }
    let id = ssf2_converter::projectile_gen::projectile_content_id("mario_fireball");

    // (nothing given, nothing beside it, no game: not found)
    shared::note_packages(&[]);
    let mut want = std::collections::BTreeSet::from([id.clone()]);
    assert!(ssf2_converter::image_extractor::pull_shared_projectiles(&mut want, None).is_empty());

    // the file that has it, given
    shared::note_packages(&[mario]);
    let got = ssf2_converter::image_extractor::pull_shared_projectiles(&mut want, None);
    assert!(want.is_empty(), "mario.ssf was given and the fireball is still wanted");
    assert_eq!(got.len(), 1);

    shared::note_missing(None);
    shared::note_missing(Some("lucario_nspec_a"));
    shared::note_missing(Some("lucario_nspec_a"));
    let missing = shared::take_missing();
    assert!(missing.costumes);
    assert_eq!(missing.borrowed, ["lucario_nspec_a"]);
    assert!(shared::take_missing().borrowed.is_empty(), "taking the list empties it");
}
