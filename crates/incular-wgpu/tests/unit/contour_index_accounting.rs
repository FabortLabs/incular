use super::*;

impl ContourIndex {
    pub(in crate::geometry) fn scratch_bytes(&self) -> usize {
        self.entries.capacity() * std::mem::size_of::<Entry>()
            + self.nodes.capacity() * std::mem::size_of::<Node>()
    }
}
