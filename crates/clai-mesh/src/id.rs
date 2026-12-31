//! Typed indices of mesh elements.

/// Stored in place of an index when there is none.
pub(crate) const NONE: u32 = u32::MAX;
/// Stored in place of an index when the element itself was removed.
pub(crate) const REMOVED: u32 = u32::MAX - 1;
/// Largest number of slots per element type.
pub(crate) const MAX_SLOTS: usize = (u32::MAX - 2) as usize;

macro_rules! id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub(crate) u32);

        impl $name {
            /// Position in attribute layers and tag lists.
            pub fn index(self) -> usize {
                self.0 as usize
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.0.fmt(f)
            }
        }
    };
}

id!(
    /// A vertex.
    VertId
);
id!(
    /// One direction of an edge. With a face to its left it is also the corner of that
    /// face at the vertex where it starts.
    HalfId
);
id!(
    /// An undirected edge. It owns the half-edges `2 * i` and `2 * i + 1`.
    EdgeId
);
id!(
    /// A face with three or more corners.
    FaceId
);

impl HalfId {
    /// The other direction of the same edge.
    pub fn twin(self) -> HalfId {
        HalfId(self.0 ^ 1)
    }

    pub fn edge(self) -> EdgeId {
        EdgeId(self.0 >> 1)
    }
}

impl EdgeId {
    pub fn halves(self) -> [HalfId; 2] {
        [HalfId(self.0 << 1), HalfId(self.0 << 1 | 1)]
    }
}
