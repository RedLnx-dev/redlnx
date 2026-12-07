// RedLnx - 2026 - Read the manifesto : https://redlnx.dev
// Agpl3 - © Daniele Di Egidio
//
//
//                  ▄
//                  █   ▄
//                 █▀  ▄▀
//               ▄██▒▄▄█
//              ▄███▄▄███▄▄
//    ▒▒▒▒▒▒▒▒▒▄████████████      ██████╗ ███████╗██████╗ ██╗     ███╗   ██╗██╗  ██╗
//      ▒▒▒▒▒▒▀███████████▄██▄    ██╔══██╗██╔════╝██╔══██╗██║     ████╗  ██║╚██╗██╔╝
//        ▒▒▒▒▄████████████████   ██████╔╝█████╗  ██║  ██║██║     ██╔██╗ ██║ ╚███╔╝
//           ▄████████████████    ██╔══██╗██╔══╝  ██║  ██║██║     ██║╚██╗██║ ██╔██╗
//          ▄███████████▀▀▀▀▀▀    ██║  ██║███████╗██████╔╝███████╗██║ ╚████║██╔╝ ██╗
//          ██████▀▒▒▀██▄         ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝  ╚═╝
//         ████▀▀▒▒▒▒▒▀██▄
//        ██▀▀       ▒▒▒███
//       ▀▀              ▀▀█
//
//    "The old world is dying, and the new world struggles to be born: now is the time of monsters."
//    A. Gramsci
//

//! Average linkage (UPGMA) by the nearest-neighbour chain over an exact
//! condensed matrix, keeping the merges at or below a cut. Average linkage is
//! reducible: a pair of mutual nearest neighbours farther apart than the cut
//! never merges, so both leave the chain at once.

use rayon::prelude::*;

/// The distances of `n` items, the upper triangle row by row.
pub struct Dissimilarity {
    n: usize,
    values: Vec<f32>,
}

impl Dissimilarity {
    /// `distance(i, j)` for every `i < j`, rows filled in parallel;
    /// `f32::INFINITY` keeps a pair apart.
    pub fn new(n: usize, distance: impl Fn(usize, usize) -> f32 + Sync) -> Self {
        let mut values = vec![0.0f32; n * n.saturating_sub(1) / 2];
        let mut rows = Vec::with_capacity(n);
        let mut rest = values.as_mut_slice();
        for i in 0..n {
            let (row, tail) = rest.split_at_mut(n - 1 - i);
            rows.push(row);
            rest = tail;
        }
        rows.into_par_iter().enumerate().for_each(|(i, row)| {
            for (offset, value) in row.iter_mut().enumerate() {
                *value = distance(i, i + 1 + offset);
            }
        });
        Self { n, values }
    }

    pub fn len(&self) -> usize {
        self.n
    }

    pub fn is_empty(&self) -> bool {
        self.n == 0
    }

    fn index(&self, i: usize, j: usize) -> usize {
        let (i, j) = if i < j { (i, j) } else { (j, i) };
        self.n * i - i * (i + 1) / 2 + (j - i - 1)
    }

    pub fn distance(&self, i: usize, j: usize) -> f32 {
        self.values[self.index(i, j)]
    }

    fn set(&mut self, i: usize, j: usize, value: f32) {
        let index = self.index(i, j);
        self.values[index] = value;
    }
}

struct Clusters {
    matrix: Dissimilarity,
    size: Vec<f64>,
    active: Vec<bool>,
    /// A merged slot points to the slot that absorbed it.
    parent: Vec<usize>,
}

impl Clusters {
    fn root(&self, mut slot: usize) -> usize {
        while self.parent[slot] != slot {
            slot = self.parent[slot];
        }
        slot
    }

    /// Slot `b` absorbs slot `a`, its distances the size-weighted means.
    fn merge(&mut self, a: usize, b: usize) {
        let (size_a, size_b) = (self.size[a], self.size[b]);
        for k in 0..self.matrix.n {
            if self.active[k] && k != a && k != b {
                let mean = (size_a * f64::from(self.matrix.distance(a, k))
                    + size_b * f64::from(self.matrix.distance(b, k)))
                    / (size_a + size_b);
                self.matrix.set(b, k, mean as f32);
            }
        }
        self.size[b] += size_a;
        self.active[a] = false;
        self.parent[a] = b;
    }

    /// The active slot nearest to `a`, `prefer` on a tie.
    fn nearest(&self, a: usize, prefer: Option<usize>) -> (usize, f32) {
        let mut best = prefer.map(|slot| (slot, self.matrix.distance(a, slot)));
        for k in (0..self.matrix.n).filter(|&k| self.active[k] && k != a) {
            let distance = self.matrix.distance(a, k);
            if best.is_none_or(|(_, nearest)| distance < nearest) {
                best = Some((k, distance));
            }
        }
        best.expect("a second active cluster")
    }
}

/// Each item's cluster, numbered from 0 in the order of the items' first
/// appearance: the items of each `together` set are merged first whatever
/// their distance, then clusters merge by average linkage while the merge
/// distance is at most `cut`.
pub fn average_linkage(matrix: Dissimilarity, together: &[Vec<usize>], cut: f64) -> Vec<usize> {
    average_linkage_watched(matrix, together, cut, &mut |_| {})
}

/// Items of a long linkage between two calls of its watcher.
const WATCH_EVERY: usize = 256;

/// [`average_linkage`], telling `settled` how many items have left the
/// running as it goes.
pub fn average_linkage_watched(
    matrix: Dissimilarity,
    together: &[Vec<usize>],
    cut: f64,
    settled: &mut dyn FnMut(usize),
) -> Vec<usize> {
    let n = matrix.n;
    let mut clusters = Clusters {
        matrix,
        size: vec![1.0; n],
        active: vec![true; n],
        parent: (0..n).collect(),
    };
    for set in together {
        for pair in set.windows(2) {
            let (a, b) = (clusters.root(pair[1]), clusters.root(pair[0]));
            if a != b {
                clusters.merge(a, b);
            }
        }
    }
    let mut remaining = clusters.active.iter().filter(|active| **active).count();
    let mut chain: Vec<usize> = Vec::new();
    let mut start = 0;
    let mut told = n - remaining;
    while remaining > 1 {
        if n - remaining >= told + WATCH_EVERY {
            told = n - remaining;
            settled(told);
        }
        if chain.is_empty() {
            while !clusters.active[start] {
                start += 1;
            }
            chain.push(start);
        }
        let (a, b, distance) = loop {
            let a = chain[chain.len() - 1];
            let previous = chain.len().checked_sub(2).map(|index| chain[index]);
            let (b, distance) = clusters.nearest(a, previous);
            if Some(b) == previous {
                break (a, b, distance);
            }
            chain.push(b);
        };
        chain.truncate(chain.len() - 2);
        if f64::from(distance) <= cut {
            clusters.merge(a, b);
            remaining -= 1;
        } else {
            clusters.active[a] = false;
            clusters.active[b] = false;
            remaining -= 2;
        }
    }
    let mut label = vec![usize::MAX; n];
    let mut next = 0;
    (0..n)
        .map(|item| {
            let root = clusters.root(item);
            if label[root] == usize::MAX {
                label[root] = next;
                next += 1;
            }
            label[root]
        })
        .collect()
}
