use crate::analysis::Value;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, Bound};
use std::ops::Range;

/// A compact memory range representation
///
/// A range represents 32-bit values repeated.
///
/// If a value does not exist in the physical maps, it is the
/// Undefined value. All values are undefined by default.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct MemoryRangeMap {
    ranges: BTreeMap<i32, (i32, Value)>,
}

impl PartialEq for MemoryRangeMap {
    fn eq(&self, other: &Self) -> bool {
        self.ranges.iter().eq(other.ranges.iter())
    }
}
impl Eq for MemoryRangeMap {}

impl Default for MemoryRangeMap {
    fn default() -> Self {
        Self::new()
    }
}

impl MemoryRangeMap {
    #[must_use]
    pub fn new() -> Self {
        Self {
            ranges: BTreeMap::new(),
        }
    }

    #[must_use]
    pub fn get(&self, offset: i32) -> Value {
        if let Some((_, &(end_off, ref val))) = self.ranges.range(..=offset).next_back() {
            if offset < end_off {
                return *val;
            }
        }
        Value::Undefined
    }
    /// Round `offset` down to a multiple of 4.
    #[must_use]
    pub fn align_down(offset: i32) -> i32 {
        offset & !3
    }

    /// Round `offset` up to a multiple of 4, saturating at `i32::MAX`
    /// (which the map treats as an open upper bound).
    #[must_use]
    pub fn align_up(offset: i32) -> i32 {
        offset.checked_add(3).map_or(i32::MAX, Self::align_down)
    }

    /// Ensure offset is aligned to 4 bytes
    fn assert_aligned(offset: i32) {
        assert!(
            !(offset % 4 != 0 && offset != i32::MAX),
            "Offset {offset:#X} is not aligned to 4 bytes"
        );
    }

    /// Insert range.
    ///
    /// # Panics
    ///
    /// Panics if range is empty or is not increasing
    pub fn insert_range(&mut self, offset: Range<i32>, val: Value) {
        assert!(
            offset.start < offset.end,
            "Range must be non-empty and increasing"
        );
        Self::assert_aligned(offset.start);
        Self::assert_aligned(offset.end);

        for (start, (end, old_val)) in self.ranges_overlapping(&offset) {
            self.ranges.remove(&start);
            if start < offset.start {
                self.ranges.insert(start, (offset.start, old_val));
            }
            if offset.end < end {
                self.ranges.insert(offset.end, (end, old_val));
            }
        }

        self.ranges
            .insert(offset.start, (offset.end, val.canonicalize()));

        self.merge_neighbors();
    }

    fn ranges_overlapping(&self, offset: &Range<i32>) -> Vec<(i32, (i32, Value))> {
        self.ranges
            .range(..offset.end)
            .rev()
            .take_while(|(_, (end, _))| *end > offset.start)
            .map(|(start, range)| (*start, *range))
            .collect()
    }

    pub fn join_range(&mut self, offset: Range<i32>, val: Value) {
        let mut other_map = MemoryRangeMap::new();
        other_map.insert_range(offset, val);
        self.join(&other_map);
    }

    pub fn insert(&mut self, offset: i32, value: Value) {
        self.insert_range(offset..offset + 4, value);
    }

    fn merge_neighbors(&mut self) {
        let mut merged = BTreeMap::new();
        let mut iter = self.ranges.iter();

        let Some((&first_start, &(first_end, first_val))) = iter.next() else {
            return;
        };
        let (mut start, mut end, mut val) = (first_start, first_end, first_val);

        for (&next_start, &(next_end, next_val)) in iter {
            if end == next_start && val == next_val {
                end = next_end;
            } else {
                merged.insert(start, (end, val));
                (start, end, val) = (next_start, next_end, next_val);
            }
        }
        merged.insert(start, (end, val));
        self.ranges = merged
            .into_iter()
            .filter(|&(_, (_, ref v))| *v != Value::Undefined)
            .collect();
    }

    pub fn dump(&self, f: &mut impl std::fmt::Write) -> std::fmt::Result {
        for (idx, (&start, &(end, val))) in self.ranges.iter().enumerate() {
            write!(
                f,
                "{}R+[{:#010X}] +{:#0X} => {}",
                if idx == 0 { "" } else { " ; " },
                start,
                end.abs_diff(start),
                val
            )?;
        }
        Ok(())
    }

    pub fn join(&mut self, other: &MemoryRangeMap) {
        let mut split_points: BTreeSet<i32> = BTreeSet::new();

        // Collect all split points (start and end of each range) from both maps
        // We need to insert the ends of the range as well as it could signify the
        // start of an undefined section
        for (start, (end, _)) in self.ranges.iter().chain(other.ranges.iter()) {
            split_points.insert(*start);
            split_points.insert(*end);
        }

        for start in split_points.iter().copied() {
            let end = split_points
                .range((Bound::Excluded(start), Bound::Included(i32::MAX)))
                .next()
                .copied()
                .unwrap_or(i32::MAX);
            if start == end {
                continue;
            }
            let self_val = self.get(start);
            let other_val = other.get(start);
            let new_val = self_val.join(other_val);
            self.insert_range(start..end, new_val);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dump(map: &MemoryRangeMap) -> String {
        let mut s = String::new();
        map.dump(&mut s).unwrap();
        s
    }

    #[test]
    fn insert_keeps_the_end_of_a_range_it_partly_covers() {
        let mut mem = MemoryRangeMap::new();
        mem.insert_range(8..16, Value::Const(1));
        mem.insert_range(0..12, Value::Const(2));
        assert_eq!(mem.get(12), Value::Const(1));
        assert_eq!(
            dump(&mem),
            "R+[0x00000000] +0xC => 2 ; R+[0x0000000C] +0x4 => 1"
        );
    }

    #[test]
    fn insert_single_const() {
        let mut mem = MemoryRangeMap::new();
        mem.insert(0x00, Value::Const(123));
        assert_eq!(dump(&mem), "R+[0x00000000] +0x4 => 123");
    }

    #[test]
    fn insert_single_const_negative() {
        let mut mem = MemoryRangeMap::new();
        mem.insert(-8, Value::Const(123));
        assert_eq!(dump(&mem), "R+[0xFFFFFFF8] +0x4 => 123");
    }

    #[test]
    fn dump_range_longer_than_i32_max() {
        let mut mem = MemoryRangeMap::new();
        mem.insert_range(i32::MIN..i32::MAX, Value::Unknown);
        assert_eq!(dump(&mem), "R+[0x80000000] +0xFFFFFFFF => T");
    }

    #[test]
    fn insert_multiple_same_value_merge() {
        let mut mem = MemoryRangeMap::new();
        mem.insert(0x00, Value::Unknown);
        mem.insert(0x04, Value::Unknown);
        mem.insert(0x08, Value::Unknown);
        assert_eq!(dump(&mem), "R+[0x00000000] +0xC => T");
    }

    #[test]
    fn insert_different_values_no_merge() {
        let mut mem = MemoryRangeMap::new();
        mem.insert(0x00, Value::Unknown);
        mem.insert(0x04, Value::Const(1));
        mem.insert(0x08, Value::Unknown);
        assert_eq!(
            dump(&mem),
            "R+[0x00000000] +0x4 => T ; R+[0x00000004] +0x4 => 1 ; R+[0x00000008] +0x4 => T"
        );
    }

    #[test]
    fn insert_range_values() {
        let mut mem = MemoryRangeMap::new();
        mem.insert(0x00, Value::Unknown);
        mem.insert(0x04, Value::Const(1));
        mem.insert(0x08, Value::Unknown);
        assert_eq!(
            dump(&mem),
            "R+[0x00000000] +0x4 => T ; R+[0x00000004] +0x4 => 1 ; R+[0x00000008] +0x4 => T"
        );

        mem.insert_range(0..8, Value::Const(2));
        assert_eq!(
            dump(&mem),
            "R+[0x00000000] +0x8 => 2 ; R+[0x00000008] +0x4 => T"
        );
        mem.insert_range(4..12, Value::Const(3));
        assert_eq!(
            dump(&mem),
            "R+[0x00000000] +0x4 => 2 ; R+[0x00000004] +0x8 => 3"
        );
    }
    #[test]
    fn remove_middle_value_and_merge() {
        let mut mem = MemoryRangeMap::new();
        mem.insert(0x00, Value::Unknown);
        mem.insert(0x04, Value::Unknown);
        mem.insert(0x08, Value::Unknown);
        assert_eq!(dump(&mem), "R+[0x00000000] +0xC => T");

        mem.insert(0x04, Value::Const(42));
        assert_eq!(
            dump(&mem),
            "R+[0x00000000] +0x4 => T ; R+[0x00000004] +0x4 => 42 ; R+[0x00000008] +0x4 => T"
        );

        mem.insert(0x04, Value::Unknown);
        assert_eq!(dump(&mem), "R+[0x00000000] +0xC => T");

        mem.insert(0x04, Value::Undefined);
        assert_eq!(
            dump(&mem),
            "R+[0x00000000] +0x4 => T ; R+[0x00000008] +0x4 => T"
        );
    }

    #[test]
    fn query_default_undefined() {
        let mem = MemoryRangeMap::new();
        assert_eq!(mem.get(0x00), Value::Undefined);
        assert_eq!(dump(&mem), "");
    }

    #[test]
    fn insert_and_get() {
        let mut mem = MemoryRangeMap::new();
        mem.insert(0x20, Value::Const(999));
        assert_eq!(mem.get(0x20), Value::Const(999));
        assert_eq!(dump(&mem), "R+[0x00000020] +0x4 => 999");
    }

    #[test]
    fn insert_and_overwrite() {
        let mut mem = MemoryRangeMap::new();
        mem.insert(0x00, Value::Unknown);
        mem.insert(0x00, Value::Const(5));
        assert_eq!(dump(&mem), "R+[0x00000000] +0x4 => 5");
    }

    #[test]
    fn insert_non_contiguous_values() {
        let mut mem = MemoryRangeMap::new();
        mem.insert(0x00, Value::Const(1));
        mem.insert(0x10, Value::Const(2));
        mem.insert(0x20, Value::Const(3));
        assert_eq!(
            dump(&mem),
            "R+[0x00000000] +0x4 => 1 ; R+[0x00000010] +0x4 => 2 ; R+[0x00000020] +0x4 => 3"
        );
    }

    #[test]
    fn remove_all_values() {
        let mut mem = MemoryRangeMap::new();
        for i in 0..4 {
            mem.insert(i * 4, Value::Const(i));
        }
        for i in 0..4 {
            mem.insert(i * 4, Value::Undefined);
        }
        assert_eq!(dump(&mem), "");
    }

    #[test]
    fn align_down_and_up() {
        assert_eq!(MemoryRangeMap::align_down(-18), -20);
        assert_eq!(MemoryRangeMap::align_up(-18), -16);
        assert_eq!(MemoryRangeMap::align_down(-16), -16);
        assert_eq!(MemoryRangeMap::align_up(-16), -16);
        assert_eq!(MemoryRangeMap::align_down(13), 12);
        assert_eq!(MemoryRangeMap::align_up(13), 16);
        assert_eq!(MemoryRangeMap::align_up(i32::MAX - 1), i32::MAX);
        assert_eq!(MemoryRangeMap::align_down(i32::MIN), i32::MIN);
    }

    #[test]
    fn alignment_check_panics() {
        let result = std::panic::catch_unwind(|| {
            let mut mem = MemoryRangeMap::new();
            let unaligned_offset = 3;
            mem.insert(unaligned_offset, Value::Unknown);
        });
        assert!(result.is_err());
    }

    fn make_map(pairs: Vec<(i32, Value)>) -> MemoryRangeMap {
        let mut map = MemoryRangeMap::new();
        for (offset, val) in pairs {
            map.insert(offset, val);
        }
        map
    }

    #[test]
    fn join_with_equal_ranges() {
        let mut a = make_map(vec![(0, Value::Const(42))]);
        let b = make_map(vec![(0, Value::Const(42))]);
        a.join(&b);
        assert_eq!(a.get(0), Value::Const(42));
        assert_eq!(dump(&a), "R+[0x00000000] +0x4 => 42");
    }

    #[test]
    fn join_range_joins_each_overlapped_part() {
        let mut a = make_map(vec![(0, Value::Const(1)), (4, Value::Const(2))]);
        a.join_range(4..12, Value::Const(2));
        assert_eq!(a.get(0), Value::Const(1));
        assert_eq!(a.get(4), Value::Const(2));
        assert_eq!(a.get(8), Value::Const(2));

        a.join_range(0..4, Value::Const(3));
        assert_eq!(a.get(0), Value::UnknownConst);
        assert_eq!(a.get(4), Value::Const(2));
    }

    #[test]
    fn join_with_undefined_keeps_other_value() {
        let mut a = make_map(vec![(0, Value::Undefined)]);
        let b = make_map(vec![(0, Value::Const(99))]);
        a.join(&b);
        assert_eq!(a.get(0), Value::Const(99));
        assert_eq!(dump(&a), "R+[0x00000000] +0x4 => 99");
    }

    #[test]
    fn join_with_unknown_dominates() {
        let mut a = make_map(vec![(0, Value::Unknown)]);
        let b = make_map(vec![(0, Value::Const(1))]);
        a.join(&b);
        assert_eq!(a.get(0), Value::Unknown);
        assert_eq!(dump(&a), "R+[0x00000000] +0x4 => T");
    }

    #[test]
    fn join_const_conflict_becomes_unknownconst() {
        let mut a = make_map(vec![(0, Value::Const(1))]);
        let b = make_map(vec![(0, Value::Const(2))]);
        a.join(&b);
        assert_eq!(a.get(0), Value::UnknownConst);
        assert_eq!(dump(&a), "R+[0x00000000] +0x4 => Tc");
    }

    #[test]
    fn join_different_offsets_partial_overlap() {
        let mut a = make_map(vec![(0, Value::Const(10)), (4, Value::Const(20))]);
        let b = make_map(vec![(4, Value::Const(20)), (8, Value::Const(30))]);
        a.join(&b);

        assert_eq!(a.get(0), Value::Const(10));
        assert_eq!(a.get(4), Value::Const(20));
        assert_eq!(a.get(8), Value::Const(30));

        let expected =
            "R+[0x00000000] +0x4 => 10 ; R+[0x00000004] +0x4 => 20 ; R+[0x00000008] +0x4 => 30";
        assert_eq!(dump(&a), expected);
    }

    #[test]
    fn join_gap_filled_with_undefined() {
        let mut a = make_map(vec![(0, Value::Const(10)), (8, Value::Const(30))]);
        let b = make_map(vec![(4, Value::Const(20))]);
        a.join(&b);

        assert_eq!(a.get(0), Value::Const(10));
        assert_eq!(a.get(4), Value::Const(20));
        assert_eq!(a.get(8), Value::Const(30));

        let expected =
            "R+[0x00000000] +0x4 => 10 ; R+[0x00000004] +0x4 => 20 ; R+[0x00000008] +0x4 => 30";
        assert_eq!(dump(&a), expected);
    }

    #[test]
    fn join_creates_non_contiguous_blocks() {
        let mut a = make_map(vec![(0, Value::Const(1)), (4, Value::Const(2))]);
        let b = make_map(vec![(4, Value::Unknown)]);

        a.join(&b);
        assert_eq!(a.get(0), Value::Const(1));
        assert_eq!(a.get(4), Value::Unknown);

        let expected = "R+[0x00000000] +0x4 => 1 ; R+[0x00000004] +0x4 => T";
        assert_eq!(dump(&a), expected);
    }

    #[test]
    fn join_stack_pointer_with_other_returns_unknown() {
        let mut a = make_map(vec![(0, Value::InitialStackPointer(0))]);
        let b = make_map(vec![(0, Value::Const(10))]);
        a.join(&b);
        assert_eq!(a.get(0), Value::Unknown);
        assert_eq!(dump(&a), "R+[0x00000000] +0x4 => T");
    }

    #[test]
    fn join_merges_when_result_values_equal() {
        let mut a = make_map(vec![(0, Value::Const(42)), (4, Value::Const(42))]);
        let b = make_map(vec![(0, Value::Undefined), (4, Value::Undefined)]);
        a.join(&b);

        assert_eq!(a.get(0), Value::Const(42));
        assert_eq!(a.get(4), Value::Const(42));
        assert_eq!(dump(&a), "R+[0x00000000] +0x8 => 42");
    }
}
