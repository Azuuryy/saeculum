//! Dense integer identifiers. Each one indexes struct-of-arrays storage directly.

macro_rules! dense_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub u32);

        impl $name {
            /// Index into the struct-of-arrays storage for this kind of object.
            #[inline]
            pub fn index(self) -> usize {
                self.0 as usize
            }

            /// Builds an id from a storage index.
            ///
            /// # Panics
            /// Panics if `index` does not fit in a `u32`.
            #[inline]
            pub fn from_index(index: usize) -> Self {
                Self(u32::try_from(index).expect(concat!(stringify!($name), " overflow")))
            }
        }
    };
}

dense_id!(
    /// A location: the smallest map unit, where the simulation runs.
    LocId
);
dense_id!(
    /// A province: a group of roughly 5 to 10 adjacent locations.
    ProvId
);
dense_id!(
    /// A country (tag).
    CountryId
);
dense_id!(
    /// An army. Ids are assigned in creation order and never reused.
    ArmyId
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_round_trips() {
        assert_eq!(LocId::from_index(30_000).index(), 30_000);
        assert_eq!(ProvId::from_index(7), ProvId(7));
    }
}
