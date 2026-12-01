//! wrappers: plain names for things inside a game, so an injection's script does not have to
//! name the game's own classes.
//!
//! a script asks `Peptide.getFrameRate()`. where the game keeps its frame rate is written here,
//! once, and nowhere a script author has to read or copy it. each row is a name a script
//! calls and the path to the thing inside the game: a class, then the members to follow from
//! it. Peptide turns the rows into script as it loads `commands.hsx`, and hands each class to
//! the interpreter under a name of its own.
//!
//! adding one is adding a row. a row is for one game; a name the other game has no row for is
//! simply not there on it.

/// one step of the path from a class to the thing wanted
#[derive(Clone, Copy)]
enum Step {
    /// a member read
    Get(&'static str),
    /// a function called with nothing
    Call(&'static str),
}

/// a name a script calls, and what it reaches
struct Wrapper {
    /// the call, as a script writes it after `Peptide.`
    name: &'static str,
    /// the game's class the path starts from
    class: &'static str,
    path: &'static [Step],
    /// the call writes the value it is given to the end of the path, instead of reading it
    sets: bool,
}

use Step::{Call, Get};

const FRAYMAKERS: &[Wrapper] = &[
    // how many frames a second the game's loop is asked to draw
    Wrapper { name: "getFrameRate", class: "hxd.System", path: &[Get("desiredFrameRate")], sets: false },
    Wrapper { name: "setFrameRate", class: "hxd.System", path: &[Get("desiredFrameRate")], sets: true },
    // frames drawn since the game started
    Wrapper { name: "getFrameCount", class: "hxd.Timer", path: &[Get("frameCount")], sets: false },
    // ticks the match has run
    Wrapper { name: "getTickCount", class: "pxf.controllers.MatchController", path: &[Get("currentMatch"), Get("elapsedFrames")], sets: false },
    // how far the clock is from the latest tick toward the next, 0 to 1
    Wrapper { name: "sinceTick", class: "pxf.core.CoreEngine", path: &[Get("process"), Call("getFixedUpdateAccuRatio")], sets: false },
    // what the camera moves: something with x, y, scaleX and scaleY
    Wrapper {
        name: "getCameraView",
        class: "pxf.controllers.MatchController",
        path: &[Get("currentMatch"), Get("camera"), Get("STAGE"), Get("parent")],
        sets: false,
    },
];

const SSF2: &[Wrapper] = &[];

fn rows(engine: &str) -> &'static [Wrapper] {
    match engine {
        "fraymakers" => FRAYMAKERS,
        "ssf2" => SSF2,
        _ => &[],
    }
}

/// every call the wrappers add to `Peptide`, on either game: what the API notes have to cover
#[cfg(test)]
pub fn names() -> Vec<&'static str> {
    let mut all: Vec<&str> = FRAYMAKERS.iter().chain(SSF2).map(|wrapper| wrapper.name).collect();
    all.sort();
    all.dedup();
    all
}

/// the game's classes the wrappers start from, each with the name the interpreter is given it
/// under: (name for the interpreter, the class)
pub fn classes(engine: &str) -> Vec<(String, String)> {
    let mut classes: Vec<&str> = rows(engine).iter().map(|wrapper| wrapper.class).collect();
    classes.sort();
    classes.dedup();
    classes.into_iter().map(|class| (held_as(class), class.to_string())).collect()
}

/// the name the interpreter holds a class under: `some.game.Thing` is `__wrapped_some_game_Thing`
fn held_as(class: &str) -> String {
    format!("__wrapped_{}", class.replace('.', "_"))
}

/// one step of a wrapper's path, for whoever checks the path against a game
pub struct PathStep {
    pub member: &'static str,
    /// a function called, not a member read
    pub is_call: bool,
}

/// a wrapper's name, the class its path starts from, and the path: what a new build of the
/// game is checked against
pub fn paths(engine: &str) -> Vec<(&'static str, &'static str, Vec<PathStep>)> {
    rows(engine).iter().map(|wrapper| {
        let steps = wrapper.path.iter().map(|step| match step {
            Get(member) => PathStep { member, is_call: false },
            Call(member) => PathStep { member, is_call: true },
        }).collect();
        (wrapper.name, wrapper.class, steps)
    }).collect()
}

/// the wrappers as script, loaded after `commands.hsx`: one function on `Peptide` for each row.
/// every step is checked for null, so a call made when there is no match answers null instead
/// of throwing. a wrapper named in `broken` (its path is not in this build of the game) answers
/// null and touches nothing.
pub fn script(engine: &str, broken: &[&str]) -> String {
    rows(engine).iter().map(|wrapper| {
        if broken.contains(&wrapper.name) {
            format!("Peptide.{} = function() {{ null; }};", wrapper.name)
        } else {
            function_for(wrapper)
        }
    }).collect::<Vec<_>>().join("\n")
}

fn function_for(wrapper: &Wrapper) -> String {
    let (last, before) = wrapper.path.split_last().expect("a wrapper has a path");
    let mut lines = vec![format!("var at = {};", held_as(wrapper.class))];
    for step in before {
        lines.push(format!("if (at != null) at = {};", follow("at", *step)));
    }
    let (taken, end) = if wrapper.sets {
        // only a member can be written
        let Get(member) = last else { panic!("{} sets something that is not a member", wrapper.name) };
        ("value", format!("if (at != null) at.{member} = value; value;"))
    } else {
        ("", format!("if (at != null) at = {}; at;", follow("at", *last)))
    };
    lines.push(end);
    format!("Peptide.{} = function({taken}) {{ {} }};", wrapper.name, lines.join(" "))
}

fn follow(from: &str, step: Step) -> String {
    match step {
        Get(member) => format!("{from}.{member}"),
        Call(function) => format!("{from}.{function}()"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wrapper_becomes_a_null_safe_function_on_peptide() {
        let made = script("fraymakers", &[]);
        assert!(made.contains("Peptide.getFrameRate = function() { var at = __wrapped_hxd_System; if (at != null) at = at.desiredFrameRate; at; };"), "{made}");
        assert!(made.contains("Peptide.setFrameRate = function(value) { var at = __wrapped_hxd_System; if (at != null) at.desiredFrameRate = value; value; };"), "{made}");
        assert!(made.contains("if (at != null) at = at.process; if (at != null) at = at.getFixedUpdateAccuRatio(); at; };"), "{made}");
    }

    #[test]
    fn each_class_is_handed_over_once() {
        let handed = classes("fraymakers");
        let mut names: Vec<&String> = handed.iter().map(|(name, _)| name).collect();
        names.dedup();
        assert_eq!(names.len(), handed.len());
        assert!(script("ssf2", &[]).is_empty() && classes("ssf2").is_empty());
    }

    #[test]
    fn a_wrapper_that_does_not_fit_the_game_answers_null() {
        let made = script("fraymakers", &["sinceTick"]);
        assert!(made.contains("Peptide.sinceTick = function() { null; };"), "{made}");
        assert!(made.contains("Peptide.getFrameRate = function() { var at"), "{made}");
    }
}
