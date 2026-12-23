//! `data/map/node`: points of a map that somebody who walks on its own goes along.
//!
//! From eco.exe `0x8965e0`: numbers of 32 bits, for each point its id, x, height, y and the ids next to it up to -1.

pub struct Node {
    pub id: i32,
    pub cell: (i32, i32),
    pub next: Vec<i32>,
}

/// As much as there is.
pub fn parse_nodes(bytes: &[u8]) -> Vec<Node> {
    let numbers = bytes.chunks_exact(4);
    let mut numbers = numbers.map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let mut nodes = Vec::new();
    while let (Some(id), Some(x), Some(_), Some(y)) = (
        numbers.next(),
        numbers.next(),
        numbers.next(),
        numbers.next(),
    ) {
        let next = numbers.by_ref().take_while(|&n| n != -1).collect();
        nodes.push(Node {
            id,
            cell: (x, y),
            next,
        });
    }
    nodes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::Archive;
    use std::path::Path;

    #[test]
    fn every_neighbour_exists() {
        let mut archive = Archive::open(Path::new("../../data/map/node")).unwrap();
        let nodes = parse_nodes(&archive.read("10023000.node").unwrap().unwrap());
        assert_eq!(nodes.len(), 514);
        let known = |id: &i32| nodes.iter().any(|n| n.id == *id);
        assert!(nodes.iter().all(|n| n.next.iter().all(known)));
        // Cut off in the middle.
        assert!(parse_nodes(&[1; 13]).is_empty());
    }
}
