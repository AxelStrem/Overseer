//! What a thread is told for the length of one piece of work, put back when the work is over.
//!
//! Much of what a request needs - who is asking, which document, what a pass has under way - is
//! kept in thread-locals. A server's threads are used again: a request that panics is caught and
//! answered with an error, and whatever it left behind would be there for the next one, which may
//! be another person's. So nothing sets one of these and clears it by a line after the work, which
//! a panic or an early return skips: it holds one of these guards.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::hash::Hash;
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

/// Takes what was pushed off a stack again, with anything left above it, when dropped.
#[must_use = "what was pushed is taken off as soon as this is dropped"]
pub struct Pushed<T: 'static> {
    slot: &'static LocalKey<RefCell<Vec<T>>>,
    below: usize,
}

/// Have the stack hold `item` on its top for as long as the guard lives.
pub fn push<T>(slot: &'static LocalKey<RefCell<Vec<T>>>, item: T) -> Pushed<T> {
    slot.with(|held| {
        let mut held = held.borrow_mut();
        let below = held.len();
        held.push(item);
        Pushed { slot, below }
    })
}

impl<T> Drop for Pushed<T> {
    fn drop(&mut self) {
        self.slot.with(|held| held.borrow_mut().truncate(self.below));
    }
}

/// Takes a key out of the set of what is under way, when dropped.
#[must_use = "the key is taken out as soon as this is dropped"]
pub struct Entered<'k, K: Eq + Hash + 'static> {
    slot: &'static LocalKey<RefCell<HashSet<K>>>,
    key: &'k K,
}

/// Have the set hold `key` for as long as the guard lives, or nothing when it is there already.
pub fn enter<'k, K: Eq + Hash + Clone>(
    slot: &'static LocalKey<RefCell<HashSet<K>>>,
    key: &'k K,
) -> Option<Entered<'k, K>> {
    slot.with(|held| {
        let mut held = held.borrow_mut();
        if held.contains(key) {
            return None;
        }
        held.insert(key.clone());
        Some(Entered { slot, key })
    })
}

impl<K: Eq + Hash> Drop for Entered<'_, K> {
    fn drop(&mut self) {
        self.slot.with(|held| held.borrow_mut().remove(self.key));
    }
}

#[cfg(test)]
mod after_a_panic {
    use super::*;
    use std::panic::{catch_unwind, AssertUnwindSafe};

    thread_local! {
        static SAID: RefCell<Option<String>> = const { RefCell::new(None) };
        static ON: Cell<bool> = const { Cell::new(false) };
        static STACK: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
        static UNDER_WAY: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    }

    #[test]
    fn everything_is_as_it_was_before() {
        let _outer = put(&SAID, Some("outer".to_string()));
        let _below = push(&STACK, 1);
        let key = "a/b".to_string();
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let _said = put(&SAID, Some("inner".to_string()));
            let _on = put_value(&ON, true);
            let _pushed = push(&STACK, 2);
            let _entered = enter(&UNDER_WAY, &key).expect("not under way yet");
            assert!(enter(&UNDER_WAY, &key).is_none(), "entered twice");
            // Left on the stack by something that never took it off.
            STACK.with(|held| held.borrow_mut().push(3));
            panic!("on purpose");
        }));
        assert!(outcome.is_err());
        assert_eq!(SAID.with(|held| held.borrow().clone()), Some("outer".to_string()));
        assert!(!ON.get());
        assert_eq!(STACK.with(|held| held.borrow().clone()), vec![1]);
        assert!(enter(&UNDER_WAY, &key).is_some(), "still under way");
    }
}
