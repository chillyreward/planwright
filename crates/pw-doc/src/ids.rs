//! Ids for new objects: a prefix and the next free number (`v12`, `w7`, `o3`, `r2`).

use crate::DesignDocument;

/// The next unused id with `prefix`, looking across every collection so ids are never reused
/// within a document, even for a different kind of object.
pub fn next_id(doc: &DesignDocument, prefix: &str) -> String {
    let keys = doc
        .vertices
        .keys()
        .chain(doc.walls.keys())
        .chain(doc.openings.keys())
        .chain(doc.room_labels.keys())
        .chain(doc.items.keys())
        .chain(doc.electrical.keys())
        .chain(doc.materials.keys());
    let max = keys
        .filter_map(|k| k.strip_prefix(prefix))
        .filter_map(|n| n.parse::<u64>().ok())
        .max()
        .unwrap_or(0);
    format!("{prefix}{}", max + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Vertex;

    #[test]
    fn ids_count_up_from_the_highest() {
        let mut d = DesignDocument::new();
        assert_eq!(next_id(&d, "v"), "v1");
        d.vertices.insert(
            "v9".into(),
            Vertex {
                id: "v9".into(),
                x: 0,
                y: 0,
            },
        );
        assert_eq!(next_id(&d, "v"), "v10");
        assert_eq!(next_id(&d, "w"), "w1");
    }
}
