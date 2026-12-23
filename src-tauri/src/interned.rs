//! Names held once for the whole process: a parameter's name is one of a few hundred, and every
//! node of a document carries eight to ten of them; a node's type is one of a handful, and its own
//! name one of a few hundred.
//!
//! A worked-out tracker of 850 thousand parameters held 11 MB of their names, each its own
//! allocation, for 224 distinct names. A `Name` is a shared pointer into one table, so a name is
//! allocated once however many nodes carry it, and copying a node copies pointers.

use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::borrow::Borrow;
use std::collections::HashSet;
use std::hash::{BuildHasherDefault, Hash, Hasher};
use std::sync::{Arc, LazyLock};

type Fast = BuildHasherDefault<twox_hash::XxHash64>;

struct Table {
    names: HashSet<Arc<str>, Fast>,
    // How many names the table held after it was last swept: it is swept again once it has
    // doubled, so a server fed name after name keeps only those still in use.
    after_sweep: usize,
}

static TABLE: LazyLock<RwLock<Table>> = LazyLock::new(|| {
    RwLock::new(Table { names: HashSet::default(), after_sweep: 0 })
});

/// Names no table sweep is worth starting for.
const SWEEP_FROM: usize = 4096;

/// A name drawn from the process's table: compared, hashed and read as the text it holds.
#[derive(Clone)]
pub struct Name(Arc<str>);

impl Name {
    pub fn new(text: &str) -> Name {
        if let Some(found) = TABLE.read().names.get(text) {
            return Name(found.clone());
        }
        let mut table = TABLE.write();
        if let Some(found) = table.names.get(text) {
            return Name(found.clone());
        }
        if table.names.len() >= SWEEP_FROM.max(table.after_sweep * 2) {
            table.names.retain(|name| Arc::strong_count(name) > 1);
            table.after_sweep = table.names.len();
        }
        let name: Arc<str> = Arc::from(text);
        table.names.insert(name.clone());
        Name(name)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// How many distinct names the table holds: for the memory reports.
    pub fn table_len() -> usize {
        TABLE.read().names.len()
    }
}

impl std::ops::Deref for Name {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for Name {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl Borrow<str> for Name {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl PartialEq for Name {
    fn eq(&self, other: &Name) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || *self.0 == *other.0
    }
}

impl Eq for Name {}

impl PartialEq<str> for Name {
    fn eq(&self, other: &str) -> bool {
        &*self.0 == other
    }
}

impl PartialEq<&str> for Name {
    fn eq(&self, other: &&str) -> bool {
        &*self.0 == *other
    }
}

impl PartialEq<String> for Name {
    fn eq(&self, other: &String) -> bool {
        *self.0 == **other
    }
}

impl PartialEq<Name> for str {
    fn eq(&self, other: &Name) -> bool {
        self == &*other.0
    }
}

impl PartialEq<Name> for &str {
    fn eq(&self, other: &Name) -> bool {
        *self == &*other.0
    }
}

impl PartialEq<Name> for String {
    fn eq(&self, other: &Name) -> bool {
        **self == *other.0
    }
}

impl PartialOrd for Name {
    fn partial_cmp(&self, other: &Name) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Name {
    fn cmp(&self, other: &Name) -> std::cmp::Ordering {
        self.0.cmp(&other.0)
    }
}

// As the text, so that a table of names can be looked up by `&str`.
impl Hash for Name {
    fn hash<H: Hasher>(&self, state: &mut H) {
        (*self.0).hash(state)
    }
}

impl std::fmt::Debug for Name {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(&*self.0, f)
    }
}

impl std::fmt::Display for Name {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

// Held apart, as every node made from `OverseerNode::default()` asks for it: a copy of it takes no
// look in the table.
static EMPTY: LazyLock<Name> = LazyLock::new(|| Name::new(""));

impl Default for Name {
    fn default() -> Name {
        EMPTY.clone()
    }
}

impl From<&str> for Name {
    fn from(text: &str) -> Name {
        Name::new(text)
    }
}

impl From<String> for Name {
    fn from(text: String) -> Name {
        Name::new(&text)
    }
}

impl From<&String> for Name {
    fn from(text: &String) -> Name {
        Name::new(text)
    }
}

impl From<&Name> for Name {
    fn from(name: &Name) -> Name {
        name.clone()
    }
}

impl From<Name> for String {
    fn from(name: Name) -> String {
        name.0.to_string()
    }
}

impl Serialize for Name {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Name {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Name, D::Error> {
        struct Text;
        impl serde::de::Visitor<'_> for Text {
            type Value = Name;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a name")
            }
            fn visit_str<E: serde::de::Error>(self, text: &str) -> Result<Name, E> {
                Ok(Name::new(text))
            }
        }
        deserializer.deserialize_str(Text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_name_twice_is_one_allocation() {
        let a = Name::new("a_name_only_this_test_uses");
        let b = Name::from("a_name_only_this_test_uses".to_string());
        assert!(Arc::ptr_eq(&a.0, &b.0));
        assert_eq!(a, b);
        assert_eq!(a, "a_name_only_this_test_uses");
    }

    #[test]
    fn a_name_nobody_holds_is_swept_once_the_table_has_doubled() {
        let kept = Name::new("a_name_still_held_through_a_sweep");
        for i in 0..SWEEP_FROM * 3 {
            Name::new(&format!("a_passing_name_{i}"));
        }
        assert!(Name::table_len() < SWEEP_FROM * 3);
        assert!(Arc::ptr_eq(&kept.0, &Name::new("a_name_still_held_through_a_sweep").0));
    }
}
