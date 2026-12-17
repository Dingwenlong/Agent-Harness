//! Pure on-demand transform. No storage, host handles, text bodies or image data.
use std::collections::BTreeMap;

pub(super) struct Metadata<'a> {
    pub name: &'a str,
    pub version: i64,
    pub bytes: i64,
    pub hash: &'a str,
}

pub(super) fn group(selection: &[Metadata<'_>]) -> Vec<Vec<usize>> {
    let mut groups = BTreeMap::<&str, Vec<usize>>::new();
    for (index, item) in selection.iter().enumerate() {
        groups.entry(item.hash).or_default().push(index);
    }
    groups.into_values().collect()
}
