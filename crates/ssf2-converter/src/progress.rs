//! how far a conversion has got and what it is working on, told to whoever is watching (the app's
//! loader). a step says where it is within the share of the work it was handed, from 0 to 1;
//! `part` hands a share of that on to the work it calls, so each piece counts from 0 to 1 itself.
//! the watcher and the shares belong to the thread doing the conversion.

use std::cell::RefCell;
use std::rc::Rc;

type Sink = Rc<dyn Fn(f64, &str)>;

thread_local! {
    static SINK: RefCell<Option<Sink>> = const { RefCell::new(None) };
    static SHARE: RefCell<(f64, f64)> = const { RefCell::new((0.0, 1.0)) };
    static LAST: RefCell<(f64, String)> = const { RefCell::new((-1.0, String::new())) };
}

/// watching this thread's conversions until the guard goes: `tell` hears the whole job's fraction
/// done and what it is on now
pub struct Watch(Option<Sink>);

pub fn watch(tell: impl Fn(f64, &str) + 'static) -> Watch {
    LAST.with(|l| *l.borrow_mut() = (-1.0, String::new()));
    Watch(SINK.with(|s| s.borrow_mut().replace(Rc::new(tell))))
}

impl Drop for Watch {
    fn drop(&mut self) { let old = self.0.take(); SINK.with(|s| *s.borrow_mut() = old); }
}

/// the work done so far is `at` of this share, and it is now on `what`. said again only when it
/// moves by a fraction of a percent or the words change, so a loop can say it every turn
pub fn step(at: f64, what: &str) {
    let Some(sink) = SINK.with(|s| s.borrow().clone()) else { return };
    let (lo, hi) = SHARE.with(|s| *s.borrow());
    let whole = lo + (hi - lo) * at.clamp(0.0, 1.0);
    let news = LAST.with(|l| {
        let mut l = l.borrow_mut();
        let fresh = l.1 != what || whole - l.0 >= 0.004;
        if fresh { *l = (whole, what.to_string()); }
        fresh
    });
    if news { sink(whole, what); }
}

/// the work from `from` to `to` of this share, handed on until the guard goes: steps inside it
/// count from 0 to 1 again
pub struct Part((f64, f64));

pub fn part(from: f64, to: f64) -> Part {
    Part(SHARE.with(|s| {
        let mut s = s.borrow_mut();
        let old = *s;
        let w = old.1 - old.0;
        *s = (old.0 + w * from.clamp(0.0, 1.0), old.0 + w * to.clamp(0.0, 1.0));
        old
    }))
}

impl Drop for Part {
    fn drop(&mut self) { let old = self.0; SHARE.with(|s| *s.borrow_mut() = old); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn a_part_counts_within_the_share_it_was_handed() {
        let heard = Rc::new(RefCell::new(Vec::new()));
        let h = heard.clone();
        let _w = watch(move |at, what| h.borrow_mut().push((at, what.to_string())));
        step(0.0, "start");
        {
            let _p = part(0.5, 0.9);
            step(0.5, "half of the second piece");
            let _q = part(0.0, 0.5);
            step(1.0, "inner done");
        }
        step(1.0, "done");
        let got: Vec<(f64, String)> = heard.borrow().clone();
        let at: Vec<f64> = got.iter().map(|g| (g.0 * 1000.0).round() / 1000.0).collect();
        assert_eq!(at, vec![0.0, 0.7, 0.7, 1.0], "{got:?}");
    }

    #[test]
    fn nobody_watching_hears_nothing_and_breaks_nothing() {
        step(0.5, "unheard");
        let _p = part(0.2, 0.4);
        step(1.0, "unheard");
    }
}
