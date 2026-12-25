//! The sorted sequence of both map profiles, as chunks in order.
//!
//! Up to `CHUNK` rows it is one chunk without a directory; a full chunk splits,
//! so a change moves rows of one chunk at any size. Two neighbours that together
//! fill half a chunk or less are joined. The generated C and the web host keep
//! the same shape, and every engine numbers the rows by their rank.
use std::cmp::Ordering;
use std::collections::VecDeque;

const CHUNK: usize = 512;

/// Where the first comparison of an update looks: beside the last insertion.
/// It predicts one comparison, never a key or an answer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Probe {
    First,
    Middle,
    Last,
}

impl Probe {
    pub(super) fn after_insert(index: usize, len: usize) -> Self {
        if index + 1 == len {
            Self::Last
        } else if index == 0 {
            Self::First
        } else {
            Self::Middle
        }
    }
}

#[derive(Debug)]
pub(super) struct SortedRows<T> {
    /// At least one chunk; only a single one may be empty.
    chunks: Vec<VecDeque<T>>,
    /// The rank of the first row of each chunk.
    starts: Vec<usize>,
    len: usize,
}

/// `row` between `low` and `high` in one chunk.
fn search_chunk<T, E>(
    chunk: &VecDeque<T>,
    mut low: usize,
    mut high: usize,
    compare: &impl Fn(&T) -> Result<Ordering, E>,
) -> Result<Result<usize, usize>, E> {
    while low < high {
        let middle = low + (high - low) / 2;
        match compare(&chunk[middle])? {
            Ordering::Equal => return Ok(Ok(middle)),
            Ordering::Less => low = middle + 1,
            Ordering::Greater => high = middle,
        }
    }
    Ok(Err(low))
}

impl<T> SortedRows<T> {
    pub(super) fn new() -> Self {
        Self {
            chunks: vec![VecDeque::new()],
            starts: vec![0],
            len: 0,
        }
    }

    pub(super) fn len(&self) -> usize {
        self.len
    }

    /// The chunk that holds `rank`, or the last one for the rank at the end.
    fn chunk(&self, rank: usize) -> usize {
        if self.chunks.len() == 1 {
            return 0;
        }
        self.starts.partition_point(|start| *start <= rank) - 1
    }

    pub(super) fn get(&self, rank: usize) -> Option<&T> {
        let at = self.chunk(rank);
        self.chunks[at].get(rank - self.starts[at])
    }

    pub(super) fn get_mut(&mut self, rank: usize) -> Option<&mut T> {
        let at = self.chunk(rank);
        self.chunks[at].get_mut(rank - self.starts[at])
    }

    /// The rank of the row that `compare` calls equal, or the one where it
    /// belongs.
    pub(super) fn search<E>(
        &self,
        probe: Probe,
        compare: impl Fn(&T) -> Result<Ordering, E>,
    ) -> Result<Result<usize, usize>, E> {
        let (mut low, mut high) = (0, self.len);
        let predicted = match probe {
            Probe::Middle => None,
            Probe::First => Some(0),
            Probe::Last => self.len.checked_sub(1),
        };
        if let Some((rank, row)) = predicted.and_then(|rank| Some((rank, self.get(rank)?))) {
            match compare(row)? {
                Ordering::Equal => return Ok(Ok(rank)),
                Ordering::Less => low = rank + 1,
                Ordering::Greater => high = rank,
            }
        }
        if self.chunks.len() == 1 || low == high {
            return search_chunk(&self.chunks[0], low, high, &compare);
        }
        let (mut first, mut last) = (0, self.chunks.len());
        while last - first > 1 {
            let middle = first + (last - first) / 2;
            match compare(&self.chunks[middle][0])? {
                Ordering::Equal => return Ok(Ok(self.starts[middle])),
                Ordering::Less => first = middle,
                Ordering::Greater => last = middle,
            }
        }
        let (chunk, start) = (&self.chunks[first], self.starts[first]);
        Ok(match search_chunk(chunk, 0, chunk.len(), &compare)? {
            Ok(rank) => Ok(start + rank),
            Err(rank) => Err(start + rank),
        })
    }

    /// An empty chunk before the chunk `at`, for the rows from `start` on.
    /// Without memory, change nothing and give `None`.
    fn open(&mut self, at: usize, start: usize) -> Option<()> {
        let mut added = VecDeque::new();
        added.try_reserve_exact(CHUNK).ok()?;
        self.chunks.try_reserve(1).ok()?;
        self.starts.try_reserve(1).ok()?;
        self.chunks.insert(at, added);
        self.starts.insert(at, start);
        Some(())
    }

    /// Insert `row` at `rank`. Without memory the rows stay as they are and the
    /// result is `None`.
    pub(super) fn insert(&mut self, rank: usize, row: T) -> Option<()> {
        let mut at = self.chunk(rank);
        let mut place = rank - self.starts[at];
        if self.chunks[at].len() < CHUNK {
            self.chunks[at].try_reserve(1).ok()?;
        } else if rank == self.len {
            // At either end the full chunk stays, so sorted input packs.
            at += 1;
            place = 0;
            self.open(at, rank)?;
        } else if rank == 0 {
            self.open(0, 0)?;
        } else {
            let half = CHUNK / 2;
            self.open(at + 1, self.starts[at] + half)?;
            let (left, right) = self.chunks.split_at_mut(at + 1);
            right[0].extend(left[at].drain(half..));
            if place > half {
                at += 1;
                place -= half;
            }
        }
        self.chunks[at].insert(place, row);
        self.len += 1;
        for start in &mut self.starts[at + 1..] {
            *start += 1;
        }
        Some(())
    }

    pub(super) fn remove(&mut self, rank: usize) -> Option<T> {
        let at = self.chunk(rank);
        let removed = self.chunks[at].remove(rank - self.starts[at])?;
        self.len -= 1;
        for start in &mut self.starts[at + 1..] {
            *start -= 1;
        }
        if self.chunks[at].is_empty() && self.chunks.len() > 1 {
            self.chunks.remove(at);
            self.starts.remove(at);
        } else {
            self.join(at);
            if at > 0 {
                self.join(at - 1);
            }
        }
        Some(removed)
    }

    /// Join the chunks `at` and `at + 1` where they fill half a chunk or less.
    /// Without memory both stay, which changes no result.
    fn join(&mut self, at: usize) {
        let [left, right] = match self.chunks.get_mut(at..) {
            Some([left, right, ..]) => [left, right],
            _ => return,
        };
        if left.len() + right.len() > CHUNK / 2 || left.try_reserve(right.len()).is_err() {
            return;
        }
        left.append(right);
        self.chunks.remove(at + 1);
        self.starts.remove(at + 1);
    }
}

/// The same rows in the same order; how they are divided is no difference.
impl<T: PartialEq> PartialEq for SortedRows<T> {
    fn eq(&self, other: &Self) -> bool {
        self.len == other.len
            && self
                .chunks
                .iter()
                .flatten()
                .eq(other.chunks.iter().flatten())
    }
}

#[cfg(test)]
#[path = "sorted_rows/tests.rs"]
mod tests;
