//! Node metadata must be `'static` (see [`NodeInfo`](crate::graph::NodeInfo)),
//! but script metadata is only known at runtime. It is leaked once per
//! distinct content, so reloading unchanged scripts does not allocate and
//! memory only grows with actual edits.

use std::{collections::BTreeSet, sync::Mutex};

pub(super) fn intern(text: &str) -> &'static str {
    static TABLE: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());

    let mut table = TABLE.lock().unwrap();
    if let Some(&interned) = table.get(text) {
        return interned;
    }
    let interned: &'static str = Box::leak(text.into());
    table.insert(interned);
    interned
}

pub(super) struct SliceTable<T: 'static>(Mutex<Vec<&'static [T]>>);

impl<T: PartialEq> SliceTable<T> {
    pub(super) const fn new() -> Self {
        Self(Mutex::new(Vec::new()))
    }

    pub(super) fn intern(&self, values: Vec<T>) -> &'static [T] {
        let mut table = self.0.lock().unwrap();
        if let Some(interned) = table
            .iter()
            .copied()
            .find(|interned| *interned == &values[..])
        {
            return interned;
        }
        let interned: &'static [T] = Box::leak(values.into_boxed_slice());
        table.push(interned);
        interned
    }
}
