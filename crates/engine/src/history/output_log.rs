//! Sorted, append-only indexes derived from execution events. A branch can
//! expose a prefix of its parent's final chunk without copying any entries.
use serde::{Serialize, Serializer};
use std::{ops::Index, rc::Rc};

const CHUNK: usize = 1024;

#[derive(Default)]
pub(crate) struct OutputLog<T> {
    chunks: Vec<Rc<Vec<T>>>,
    len: usize,
}

impl<T> OutputLog<T> {
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    pub(crate) fn get(&self, i: usize) -> Option<&T> {
        (i < self.len).then(|| &self.chunks[i / CHUNK][i % CHUNK])
    }

    pub(crate) fn last(&self) -> Option<&T> {
        self.get(self.len.checked_sub(1)?)
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &T> {
        self.chunks.iter().flat_map(|c| c.iter()).take(self.len)
    }

    pub(crate) fn partition_point(&self, mut include: impl FnMut(&T) -> bool) -> usize {
        let (mut lo, mut hi) = (0, self.len);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if include(&self[mid]) {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
    }

    pub(crate) fn prefix(&self, include: impl FnMut(&T) -> bool) -> Self {
        let len = self.partition_point(include);
        Self {
            chunks: self.chunks[..len.div_ceil(CHUNK)].to_vec(),
            len,
        }
    }
}

impl<T: Ord> OutputLog<T> {
    pub(crate) fn binary_search(&self, item: &T) -> Result<usize, usize> {
        let i = self.partition_point(|v| v < item);
        if self.get(i) == Some(item) {
            Ok(i)
        } else {
            Err(i)
        }
    }
}

impl<T: Clone> OutputLog<T> {
    pub(crate) fn push(&mut self, item: T) {
        let used = self.len % CHUNK;
        if used == 0 {
            self.chunks.push(Rc::new(Vec::with_capacity(CHUNK)));
        }
        let tail = Rc::make_mut(self.chunks.last_mut().unwrap());
        // A shortened final chunk can physically contain later parent entries.
        // Trim them only after making the tail private.
        tail.truncate(used);
        tail.push(item);
        self.len += 1;
    }
}

impl<T> Index<usize> for OutputLog<T> {
    type Output = T;
    fn index(&self, i: usize) -> &T {
        self.get(i).expect("output index outside branch")
    }
}

impl<T: Serialize> Serialize for OutputLog<T> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(self.iter())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::HashSet, mem::size_of};

    #[test]
    fn shortened_tails_cannot_leak_a_parent_future() {
        let mut root = OutputLog::default();
        for n in 0..3 * CHUNK + 37 {
            root.push(2 * n);
        }
        for cut in [0, 1, CHUNK - 1, CHUNK, CHUNK + 1, 2 * CHUNK + 7, root.len()] {
            let mut fork = root.prefix(|n| *n < cut * 2);
            let mut expected = (0..cut).map(|n| 2 * n).collect::<Vec<_>>();
            assert_eq!(fork.len(), cut);
            assert_eq!(fork.get(cut), None);
            assert_eq!(fork.last(), expected.last());
            assert_eq!(
                serde_json::to_value(&fork).unwrap(),
                serde_json::to_value(&expected).unwrap()
            );
            for i in 0..CHUNK + 19 {
                let next = (cut + i) * 2 + 1;
                fork.push(next);
                expected.push(next);
                assert_eq!(fork.binary_search(&next), Ok(cut + i));
                assert_eq!(fork.binary_search(&(next - 1)), Err(cut + i));
            }
            let nested = fork.prefix(|n| *n < 2 * (cut + 2));
            assert_eq!(nested.len(), cut + 2);
            assert!(fork.iter().copied().eq(expected));
            assert_eq!(root[cut.min(root.len() - 1)], 2 * cut.min(root.len() - 1));
        }
    }

    fn retained<T>(logs: &[OutputLog<T>]) -> usize {
        let mut seen = HashSet::new();
        let mut bytes = std::mem::size_of_val(logs);
        for log in logs {
            bytes += log.chunks.capacity() * size_of::<Rc<Vec<T>>>();
            for c in &log.chunks {
                if seen.insert(Rc::as_ptr(c)) {
                    bytes += 2 * size_of::<usize>()
                        + size_of::<Vec<T>>()
                        + c.capacity() * size_of::<T>();
                }
            }
        }
        bytes
    }

    #[test]
    fn shared_prefix_storage() {
        const ENTRIES: usize = 249_990;
        const BRANCHES: usize = 64;
        let mut writes = vec![OutputLog::default()];
        let mut samples = vec![OutputLog::default()];
        for i in 0..ENTRIES {
            let id = 2 * i + 1;
            writes[0].push(id);
            samples[0].push((id, i as i16));
        }
        for _ in 1..BRANCHES {
            writes.push(writes[0].prefix(|_| true));
            samples.push(samples[0].prefix(|_| true));
        }
        let shared = retained(&writes) + retained(&samples);
        for i in 1..BRANCHES {
            let next = ENTRIES * 2 + 1;
            writes[i].push(next);
            samples[i].push((next, i as i16));
            assert_eq!(samples[i].last().unwrap().1, i as i16);
        }
        assert_eq!(samples[0].len(), ENTRIES);
        let with_append = retained(&writes) + retained(&samples);
        let old_payload = ENTRIES * BRANCHES * (size_of::<usize>() + size_of::<(usize, i16)>());
        assert!(shared < old_payload / 40);
        assert!(with_append < old_payload / 25);
        println!(
            "{}",
            serde_json::json!({
                "entries_per_index":ENTRIES, "branches":BRANCHES,
                "pointer_bytes":size_of::<usize>(), "chunk":CHUNK,
                "copied_payload_lower_bound":old_payload,
                "shared_index_bytes":shared, "after_one_append_per_child":with_append,
            })
        );
    }
}
