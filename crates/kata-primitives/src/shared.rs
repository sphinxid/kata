//! A map whose values are shared between copies of a document.
//!
//! A document is copied for each edit, to go back if it fails. With this only what is changed is
//! really copied. And two copies can tell quickly whether a value is still the same in both.

use std::borrow::Borrow;
use std::collections::{BTreeMap, btree_map};
use std::ops::{Index, RangeBounds};
use std::sync::Arc;

use crate::NodeId;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Paragraphs or tables by their id, or pictures by their name.
#[derive(Debug, PartialEq, Eq)]
pub struct SharedMap<V, K: Ord = NodeId>(BTreeMap<K, Arc<V>>);

/// The bytes of pictures or of parts of a file, by name.
pub type Files = SharedMap<Vec<u8>, String>;

impl<V, K: Ord + Clone> Clone for SharedMap<V, K> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<V, K: Ord> Default for SharedMap<V, K> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}

impl<V, K: Ord> SharedMap<V, K> {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn contains_key<Q: Ord + ?Sized>(&self, id: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        self.0.contains_key(id)
    }

    pub fn get<Q: Ord + ?Sized>(&self, id: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
    {
        self.0.get(id).map(AsRef::as_ref)
    }

    /// The value as it is shared. As long as it is not changed, it stays the same `Arc`.
    pub fn shared<Q: Ord + ?Sized>(&self, id: &Q) -> Option<&Arc<V>>
    where
        K: Borrow<Q>,
    {
        self.0.get(id)
    }

    pub fn iter_shared(&self) -> impl DoubleEndedIterator<Item = (&K, &Arc<V>)> {
        self.0.iter()
    }

    pub fn first_key_value(&self) -> Option<(&K, &V)> {
        self.0.first_key_value().map(|(id, v)| (id, v.as_ref()))
    }

    pub fn insert(&mut self, id: K, value: impl Into<Arc<V>>) -> Option<Arc<V>> {
        self.0.insert(id, value.into())
    }

    pub fn keys(&self) -> btree_map::Keys<'_, K, Arc<V>> {
        self.0.keys()
    }

    pub fn values(&self) -> impl DoubleEndedIterator<Item = &V> + Clone {
        self.0.values().map(AsRef::as_ref)
    }

    pub fn iter(&self) -> Iter<'_, V, K> {
        Iter(self.0.iter())
    }

    pub fn range(&self, range: impl RangeBounds<K>) -> impl DoubleEndedIterator<Item = (&K, &V)> {
        self.0.range(range).map(|(id, v)| (id, v.as_ref()))
    }
}

impl<V: Clone, K: Ord> SharedMap<V, K> {
    /// The value to change it. Other copies of the document keep theirs.
    pub fn get_mut<Q: Ord + ?Sized>(&mut self, id: &Q) -> Option<&mut V>
    where
        K: Borrow<Q>,
    {
        self.0.get_mut(id).map(Arc::make_mut)
    }

    pub fn remove<Q: Ord + ?Sized>(&mut self, id: &Q) -> Option<V>
    where
        K: Borrow<Q>,
    {
        self.0.remove(id).map(Arc::unwrap_or_clone)
    }

    /// All values to change them. None is shared any more afterwards: only for what may change all.
    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut V> {
        self.0.values_mut().map(Arc::make_mut)
    }

    /// As [`Self::values_mut`], with the ids.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&K, &mut V)> {
        self.0.iter_mut().map(|(id, v)| (id, Arc::make_mut(v)))
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&K, &V) -> bool) {
        self.0.retain(|id, v| keep(id, v));
    }
}

/// Goes through a [`SharedMap`].
pub struct Iter<'a, V, K = NodeId>(btree_map::Iter<'a, K, Arc<V>>);

impl<'a, V, K> Iterator for Iter<'a, V, K> {
    type Item = (&'a K, &'a V);

    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(|(id, v)| (id, v.as_ref()))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }
}

impl<V, K> DoubleEndedIterator for Iter<'_, V, K> {
    fn next_back(&mut self) -> Option<Self::Item> {
        self.0.next_back().map(|(id, v)| (id, v.as_ref()))
    }
}

impl<'a, V, K: Ord> IntoIterator for &'a SharedMap<V, K> {
    type Item = (&'a K, &'a V);
    type IntoIter = Iter<'a, V, K>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<V, K: Ord> IntoIterator for SharedMap<V, K> {
    type Item = (K, Arc<V>);
    type IntoIter = btree_map::IntoIter<K, Arc<V>>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl<V, K: Ord, W: Into<Arc<V>>> Extend<(K, W)> for SharedMap<V, K> {
    fn extend<T: IntoIterator<Item = (K, W)>>(&mut self, items: T) {
        self.0
            .extend(items.into_iter().map(|(id, v)| (id, v.into())));
    }
}

impl<V, K: Ord, W: Into<Arc<V>>> FromIterator<(K, W)> for SharedMap<V, K> {
    fn from_iter<T: IntoIterator<Item = (K, W)>>(items: T) -> Self {
        let mut map = Self::new();
        map.extend(items);
        map
    }
}

impl<V, Q: Ord + ?Sized, K: Ord + Borrow<Q>> Index<&Q> for SharedMap<V, K> {
    type Output = V;

    fn index(&self, id: &Q) -> &V {
        &self.0[id]
    }
}

impl<V: Serialize, K: Ord + Serialize> Serialize for SharedMap<V, K> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self)
    }
}

impl<'de, V, K> Deserialize<'de> for SharedMap<V, K>
where
    V: Deserialize<'de>,
    K: Ord + Deserialize<'de>,
{
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let map = BTreeMap::<K, V>::deserialize(deserializer)?;
        Ok(map.into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_share_what_is_not_changed() {
        let ids = [NodeId(1), NodeId(2)];
        let mut first: SharedMap<String> = ids.iter().map(|id| (*id, "a".to_string())).collect();
        let second = first.clone();
        first.get_mut(&ids[0]).unwrap().push('b');
        assert_eq!(
            (&first[&ids[0]], &second[&ids[0]]),
            (&"ab".into(), &"a".into())
        );
        let same = |id| Arc::ptr_eq(first.shared(id).unwrap(), second.shared(id).unwrap());
        assert!(!same(&ids[0]) && same(&ids[1]));
    }
}
