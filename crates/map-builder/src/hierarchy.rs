//! Grouping adjacent units into clusters of a target size, without crossing
//! group boundaries (for example, provinces never span two countries).

/// Cluster-size limits.
#[derive(Copy, Clone, Debug)]
pub struct Sizes {
    pub target: usize,
    pub min: usize,
    pub max: usize,
}

/// Assigns each unit to a contiguous cluster. `adj` is a symmetric
/// neighbour list, `group` forbids mixing (only units with equal group can
/// share a cluster), and `pos` is used to keep clusters compact.
///
/// Returns the cluster id of every unit; ids are dense, in creation order.
/// Deterministic: ties are broken by unit index.
pub fn cluster(adj: &[Vec<u32>], group: &[u32], pos: &[[f64; 2]], sizes: Sizes) -> Vec<u32> {
    const NONE: u32 = u32::MAX;
    let n = adj.len();
    let mut cl = vec![NONE; n];
    let mut members: Vec<Vec<u32>> = Vec::new();

    let free_neighbors = |u: usize, cl: &[u32]| {
        adj[u]
            .iter()
            .filter(|&&v| cl[v as usize] == NONE && group[v as usize] == group[u])
            .count()
    };

    // Start from the most boxed-in free unit so clusters grow inward from
    // edges and corners instead of stranding them.
    while let Some(start) = (0..n)
        .filter(|&u| cl[u] == NONE)
        .min_by_key(|&u| (free_neighbors(u, &cl), u))
    {
        let id = members.len() as u32;
        cl[start] = id;
        let mut list = vec![start as u32];
        let mut centroid = pos[start];
        while list.len() < sizes.target {
            let mut best: Option<(f64, u32)> = None;
            for &m in &list {
                for &v in &adj[m as usize] {
                    if cl[v as usize] != NONE || group[v as usize] != group[start] {
                        continue;
                    }
                    let p = pos[v as usize];
                    let d = (p[0] - centroid[0]).powi(2) + (p[1] - centroid[1]).powi(2);
                    if best.is_none_or(|(bd, bv)| d < bd || (d == bd && v < bv)) {
                        best = Some((d, v));
                    }
                }
            }
            let Some((_, v)) = best else { break };
            cl[v as usize] = id;
            list.push(v);
            let k = list.len() as f64;
            centroid[0] += (pos[v as usize][0] - centroid[0]) / k;
            centroid[1] += (pos[v as usize][1] - centroid[1]) / k;
        }
        members.push(list);
    }

    // Merge undersized clusters into their smallest compatible neighbour.
    loop {
        let mut merged = false;
        let mut order: Vec<usize> = (0..members.len())
            .filter(|&c| !members[c].is_empty() && members[c].len() < sizes.min)
            .collect();
        order.sort_by_key(|&c| (members[c].len(), c));
        for c in order {
            if members[c].is_empty() || members[c].len() >= sizes.min {
                continue;
            }
            let mut best: Option<(usize, usize)> = None;
            for &m in &members[c] {
                for &v in &adj[m as usize] {
                    let o = cl[v as usize] as usize;
                    if o == c || group[v as usize] != group[m as usize] {
                        continue;
                    }
                    let size = members[o].len();
                    if size + members[c].len() <= sizes.max
                        && best.is_none_or(|(bs, bo)| size < bs || (size == bs && o < bo))
                    {
                        best = Some((size, o));
                    }
                }
            }
            if let Some((_, o)) = best {
                let moved = std::mem::take(&mut members[c]);
                for &m in &moved {
                    cl[m as usize] = o as u32;
                }
                members[o].extend(moved);
                merged = true;
            }
        }
        if !merged {
            break;
        }
    }

    // Renumber densely, keeping creation order.
    let mut remap = vec![NONE; members.len()];
    let mut next = 0u32;
    for (c, m) in members.iter().enumerate() {
        if !m.is_empty() {
            remap[c] = next;
            next += 1;
        }
    }
    cl.iter().map(|&c| remap[c as usize]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `w` by `h` grid graph.
    fn grid(w: usize, h: usize) -> (Vec<Vec<u32>>, Vec<[f64; 2]>) {
        let mut adj = vec![Vec::new(); w * h];
        let mut pos = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                pos.push([x as f64, y as f64]);
                if x + 1 < w {
                    adj[i].push((i + 1) as u32);
                    adj[i + 1].push(i as u32);
                }
                if y + 1 < h {
                    adj[i].push((i + w) as u32);
                    adj[i + w].push(i as u32);
                }
            }
        }
        (adj, pos)
    }

    #[test]
    fn clusters_are_sized_contiguous_and_respect_groups() {
        let (adj, pos) = grid(12, 10);
        // Left half group 0, right half group 1.
        let group: Vec<u32> = (0..120).map(|i| u32::from(i % 12 >= 6)).collect();
        let sizes = Sizes {
            target: 7,
            min: 5,
            max: 10,
        };
        let cl = cluster(&adj, &group, &pos, sizes);
        let n_cl = *cl.iter().max().unwrap() as usize + 1;
        for c in 0..n_cl as u32 {
            let units: Vec<usize> = (0..120).filter(|&u| cl[u] == c).collect();
            assert!(!units.is_empty());
            assert!(units.len() <= sizes.max, "cluster {c} has {}", units.len());
            assert!(units.iter().all(|&u| group[u] == group[units[0]]));
            // Contiguous: flood fill within the cluster reaches every unit.
            let mut seen = vec![units[0]];
            let mut i = 0;
            while i < seen.len() {
                for &v in &adj[seen[i]] {
                    let v = v as usize;
                    if cl[v] == c && !seen.contains(&v) {
                        seen.push(v);
                    }
                }
                i += 1;
            }
            assert_eq!(seen.len(), units.len());
        }
        let small = (0..n_cl as u32)
            .filter(|&c| cl.iter().filter(|&&x| x == c).count() < sizes.min)
            .count();
        assert!(small * 5 <= n_cl, "{small} of {n_cl} clusters undersized");
        assert_eq!(cl, cluster(&adj, &group, &pos, sizes));
    }
}
