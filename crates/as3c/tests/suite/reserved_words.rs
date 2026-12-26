//! the decompiler keeps the written source clear of ActionScript's reserved words with its own
//! list; that list is the parser's, word for word, so what it writes is what `as3c` reads.

use as3_parser::ns::*;
use ssf2_converter::decompiler::{AS3_CONTEXTUAL, AS3_RESERVED};
use std::collections::BTreeSet;

#[test]
fn the_reserved_words_are_the_parsers() {
    // every word the parser's table turns into a token
    let table = include_str!("../../../as3-parser/parser/reserved_word.rs");
    let parsers: BTreeSet<&str> = table.split('"').skip(1).step_by(2).filter(|w| As3ReservedWord::test(w)).collect();
    let ours: BTreeSet<&str> = AS3_RESERVED.iter().copied().collect();
    assert!(!parsers.is_empty());
    assert_eq!(ours, parsers, "decompiler's AS3_RESERVED differs from the parser's reserved words");
    for w in AS3_CONTEXTUAL {
        assert!(!As3ReservedWord::test(w), "{w} is reserved by the parser: move it to AS3_RESERVED");
    }
}
