//! Compressed sparse row adjacency: all neighbour lists packed in one array.

/// Neighbour lists for `n` nodes, stored contiguously for cache-friendly iteration.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AdjacencyCsr {
    offsets: Vec<u32>,
    targets: Vec<u32>,
}

impl AdjacencyCsr {
    /// Builds an undirected adjacency from edges `(a, b)`. Each edge is stored in
    /// both directions; neighbour lists are sorted and deduplicated, so the
    /// result does not depend on edge order.
    ///
    /// # Panics
    /// Panics if an edge refers to a node `>= n`.
    pub fn from_undirected_edges(n: usize, edges: impl IntoIterator<Item = (u32, u32)>) -> Self {
        let mut lists: Vec<Vec<u32>> = vec![Vec::new(); n];
        for (a, b) in edges {
            assert!(
                (a as usize) < n && (b as usize) < n,
                "edge ({a}, {b}) out of range"
            );
            if a != b {
                lists[a as usize].push(b);
                lists[b as usize].push(a);
            }
        }
        let mut offsets = Vec::with_capacity(n + 1);
        let mut targets = Vec::new();
        offsets.push(0);
        for mut list in lists {
            list.sort_unstable();
            list.dedup();
            targets.extend_from_slice(&list);
            offsets.push(u32::try_from(targets.len()).expect("too many edges"));
        }
        Self { offsets, targets }
    }

    /// Number of nodes.
    pub fn len(&self) -> usize {
        self.offsets.len().saturating_sub(1)
    }

    /// True if there are no nodes.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Sorted neighbours of `node`.
    #[inline]
    pub fn neighbors(&self, node: usize) -> &[u32] {
        &self.targets[self.offsets[node] as usize..self.offsets[node + 1] as usize]
    }

    /// Number of nodes reachable from node 0 (or 0 if empty).
    pub fn reachable_from_first(&self) -> usize {
        if self.is_empty() {
            return 0;
        }
        let mut seen = vec![false; self.len()];
        let mut stack = vec![0usize];
        seen[0] = true;
        let mut count = 1;
        while let Some(node) = stack.pop() {
            for &next in self.neighbors(node) {
                if !seen[next as usize] {
                    seen[next as usize] = true;
                    count += 1;
                    stack.push(next as usize);
                }
            }
        }
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_symmetric_sorted_lists() {
        let adj = AdjacencyCsr::from_undirected_edges(4, [(2, 0), (0, 1), (1, 0), (3, 3)]);
        assert_eq!(adj.len(), 4);
        assert_eq!(adj.neighbors(0), &[1, 2]);
        assert_eq!(adj.neighbors(1), &[0]);
        assert_eq!(adj.neighbors(2), &[0]);
        assert!(adj.neighbors(3).is_empty());
        assert_eq!(adj.reachable_from_first(), 3);
    }
}
