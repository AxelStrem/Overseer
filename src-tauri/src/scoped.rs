//! What a thread is told for the length of one piece of work, put back when the work is over.
//!
//! Much of what a request needs - who is asking, which document, what a press has changed - is
//! kept in thread-locals. A server's threads are used again: a request that panics is caught and
//! answered with an error, and whatever it left behind would be there for the next one, which may
//! be another person's. So nothing sets one of these and clears it by a line after the work, which
//! a panic or an early return skips: it holds one of these guards.

use std::cell::{Cell, RefCell};
use std::thread::LocalKey;

/// Puts back what a slot held before `put`, when dropped.
#[must_use = "what was put is taken back as soon as this is dropped"]
pub struct Put<T: 'static> {
    slot: &'static LocalKey<RefCell<T>>,
    before: Option<T>,
}

/// Have the slot hold `value` for as long as the guard lives.
pub fn put<T>(slot: &'static LocalKey<RefCell<T>>, value: T) -> Put<T> {
    Put { slot, before: Some(slot.with(|held| held.replace(value))) }
}

impl<T> Drop for Put<T> {
    fn drop(&mut self) {
        if let Some(before) = self.before.take() {
            // Let go of outside the slot's borrow: what it held may be a whole document.
            let _held = self.slot.with(|held| held.replace(before));
        }
    }
}

/// The same for a slot that is a plain value.
#[must_use = "what was put is taken back as soon as this is dropped"]
pub struct PutValue<T: Copy + 'static> {
    slot: &'static LocalKey<Cell<T>>,
    before: T,
}

/// Have the slot hold `value` for as long as the guard lives.
pub fn put_value<T: Copy>(slot: &'static LocalKey<Cell<T>>, value: T) -> PutValue<T> {
    PutValue { slot, before: slot.with(|held| held.replace(value)) }
}

impl<T: Copy> Drop for PutValue<T> {
    fn drop(&mut self) {
        self.slot.with(|held| held.set(self.before));
    }
}

#[cfg(test)]
mod after_a_panic {
    use super::*;
    use std::panic::{catch_unwind, AssertUnwindSafe};

    thread_local! {
        static SAID: RefCell<Option<String>> = const { RefCell::new(None) };
        static ON: Cell<bool> = const { Cell::new(false) };
    }

    #[test]
    fn everything_is_as_it_was_before() {
        let _outer = put(&SAID, Some("outer".to_string()));
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let _said = put(&SAID, Some("inner".to_string()));
            let _on = put_value(&ON, true);
            panic!("on purpose");
        }));
        assert!(outcome.is_err());
        assert_eq!(SAID.with(|held| held.borrow().clone()), Some("outer".to_string()));
        assert!(!ON.get());
    }
}
