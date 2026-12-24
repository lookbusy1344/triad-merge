//! The sides that jj cancels in the conflicts of a merge with more than two sides (spec §5).

use merge_core::document::MergeDocument;
use merge_core::index::RegionIx;
use merge_core::merge3::{Kind, Source, kept_sides};

/// Each side that holds the text of a base in a conflict, so that jj drops the pair. Regions
/// are fixed for the life of a document, so the set stays correct.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cancelled(Vec<(RegionIx, usize)>);

impl Cancelled {
    /// The cancelled sides of `doc`. A three-way merge has none.
    #[must_use]
    pub fn find(doc: &MergeDocument) -> Self {
        let inputs = doc.inputs();
        if inputs.is_three_way() {
            return Self::default();
        }
        let conflicts =
            doc.region_ixs().zip(doc.regions()).filter(|(_, region)| region.kind == Kind::Conflict);
        // Ascending in both parts, as `contains` searches it.
        let sides = conflicts.flat_map(|(ix, region)| {
            let kept = kept_sides(inputs, region, &doc.options().diff);
            (0..inputs.sides().len())
                .filter(move |side| kept.binary_search(side).is_err())
                .map(move |side| (ix, side))
        });
        Self(sides.collect())
    }

    /// Whether `source` is a side that jj cancels in `region`.
    #[must_use]
    pub fn contains(&self, region: RegionIx, source: Source) -> bool {
        matches!(source, Source::Side(side) if self.0.binary_search(&(region, side)).is_ok())
    }
}

#[cfg(test)]
mod tests {
    use merge_core::document::{Labels, MergeOptions};
    use merge_core::merge3::Inputs;
    use merge_core::testing::text;

    use super::*;

    fn cancelled(sides: &[&str], bases: &[&str]) -> Cancelled {
        let texts = |all: &[&str]| all.iter().map(|one| text(one)).collect();
        let inputs = Inputs::new(texts(sides), texts(bases)).expect("one base fewer than sides");
        let doc = MergeDocument::new(inputs, MergeOptions::default(), Labels::none());
        Cancelled::find(&doc.expect("no labels"))
    }

    #[test]
    fn each_conflict_has_its_own_cancelled_sides() {
        // Regions: 0 conflict, 1 k, 2 conflict. Side 2 keeps `b`, then side 0 keeps `d`.
        let base = "b\nk\nd\n";
        let found = cancelled(&["X\nk\nd\n", "Y\nk\nP\n", "b\nk\nQ\n"], &[base, base]);
        let expected = [(RegionIx::new(0), 2), (RegionIx::new(2), 0)];
        assert_eq!(found, Cancelled(expected.to_vec()));
        assert!(found.contains(RegionIx::new(0), Source::Side(2)));
        assert!(!found.contains(RegionIx::new(0), Source::Base(2)));
        assert!(!found.contains(RegionIx::new(2), Source::Side(2)));
    }

    #[test]
    fn a_region_that_resolves_has_no_cancelled_side() {
        // Sides 0 and 1 keep `b`, so side 2 gives the result.
        assert_eq!(cancelled(&["b\n", "b\n", "X\n"], &["b\n", "b\n"]), Cancelled::default());
    }
}
