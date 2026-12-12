//! a conversion for a project kept in SSF2's format, which publishes back to the package it came
//! from. what it makes mirrors the package: one animation for each frame label of the fighter's
//! own timeline, named as the label, in the order the timeline has them, as long as the package
//! plays it (a label that places no clip of its own shows the one its timeline still has there).
//! nothing is split, added or turned the way a Fraymakers fighter needs it.

use std::cell::{Cell, RefCell};

thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
    static ORDER: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static ROOT: Cell<Option<u16>> = const { Cell::new(None) };
}

/// conversions on this thread are for a project kept in SSF2's format until the guard drops
pub fn keep() -> Guard { ON.with(|o| o.set(true)); Guard }

pub struct Guard;
impl Drop for Guard {
    fn drop(&mut self) {
        ON.with(|o| o.set(false));
        ORDER.with(|o| o.borrow_mut().clear());
        ROOT.with(|r| r.set(None));
    }
}

pub fn on() -> bool { ON.with(Cell::get) }

/// the fighter's frame labels, in its timeline's order
/// the fighter's own timeline and its labels in order, as the conversion read them
pub fn order() -> (Option<u16>, Vec<String>) { (ROOT.with(Cell::get), ORDER.with(|o| o.borrow().clone())) }

pub(crate) fn set_root(id: Option<u16>) { ROOT.with(|r| r.set(id)); }

pub(crate) fn set_order(labels: Vec<String>) { ORDER.with(|o| *o.borrow_mut() = labels); }

/// where an animation's label is in the fighter's timeline (after every label, for one that isn't)
pub(crate) fn place(name: &str) -> usize { ORDER.with(|o| o.borrow().iter().position(|l| l == name).unwrap_or(usize::MAX)) }
