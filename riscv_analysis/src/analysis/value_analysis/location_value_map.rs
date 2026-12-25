use crate::analysis::{Location, MemoryRangeMap, Value};
use crate::parser::RVRegister;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Display;
use std::ops::Range;

/// A compact in-memory representation for value analysis.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct LocValueMap {
    register_map: BTreeMap<RVRegister, Value>,
    memory_range_map: MemoryRangeMap,
    stack_pointer_escaped: bool,
}

impl Default for LocValueMap {
    fn default() -> Self {
        Self::new()
    }
}

impl LocValueMap {
    #[must_use]
    pub fn new() -> Self {
        Self {
            register_map: BTreeMap::from_iter([(RVRegister::X0, Value::Const(0))]),
            memory_range_map: MemoryRangeMap::new(),
            stack_pointer_escaped: false,
        }
    }

    #[must_use]
    pub fn get(&self, location: &Location) -> Value {
        match location {
            Location::Register(r) => self
                .register_map
                .get(r)
                .copied()
                .unwrap_or(Value::Undefined),
            Location::StackPointerOffset32(offset) => self.memory_range_map.get(*offset),
        }
    }
    pub fn insert(&mut self, location: &Location, value: Value) {
        match location {
            Location::Register(r) => {
                if r != &RVRegister::X0 {
                    if value == Value::Undefined {
                        self.register_map.remove(r);
                    } else {
                        self.register_map.insert(*r, value.canonicalize());
                    }
                }
            }
            Location::StackPointerOffset32(offset) => {
                self.memory_range_map.insert(*offset, value);
            }
        }
    }

    pub fn insert_memory_range_into_stack(&mut self, offset_range: Range<i32>, value: Value) {
        self.memory_range_map.insert_range(offset_range, value);
    }

    pub fn join_memory_range_into_stack(&mut self, offset_range: Range<i32>, value: Value) {
        self.memory_range_map.join_range(offset_range, value);
    }

    /// Record that an address in the stack was stored to memory outside the tracked stack.
    pub fn mark_stack_pointer_escaped(&mut self) {
        self.stack_pointer_escaped = true;
    }

    /// The value of a load from memory outside the tracked stack. It may be a stack address
    /// if one was ever stored there.
    #[must_use]
    pub fn untracked_memory_value(&self) -> Value {
        if self.stack_pointer_escaped {
            Value::Unknown
        } else {
            Value::UnknownConst
        }
    }

    /// The value of a load from an address that may be anywhere, in the tracked stack or not.
    #[must_use]
    pub fn any_memory_value(&self) -> Value {
        self.memory_range_map
            .values()
            .fold(self.untracked_memory_value(), Value::join)
    }

    pub fn dump(&self, f: &mut impl std::fmt::Write) -> std::fmt::Result {
        for (reg, value) in &self.register_map {
            write!(f, "{reg} => {value};")?;
        }
        if self.stack_pointer_escaped {
            write!(f, "sp escaped;")?;
        }
        self.memory_range_map.dump(f)?;
        Ok(())
    }

    /// Join for when we only need to join register values
    pub fn join_registers(&mut self, others: impl IntoIterator<Item = (RVRegister, Value)>) {
        for (reg, value) in others {
            self.register_map
                .entry(reg)
                .and_modify(|v| *v = v.join(value))
                .or_insert(value);
        }
    }

    pub fn join(&mut self, other: &LocValueMap) {
        self.join_registers(other.register_map.iter().map(|(reg, value)| (*reg, *value)));
        self.memory_range_map.join(&other.memory_range_map);
        self.stack_pointer_escaped |= other.stack_pointer_escaped;
    }
}

impl Display for LocValueMap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.dump(f)
    }
}

impl FromIterator<(RVRegister, Value)> for LocValueMap {
    fn from_iter<I: IntoIterator<Item = (RVRegister, Value)>>(iter: I) -> Self {
        Self {
            register_map: iter
                .into_iter()
                .filter(|&(reg, _)| reg != RVRegister::X0)
                .map(|(reg, value)| (reg, value.canonicalize()))
                .collect(),
            memory_range_map: MemoryRangeMap::new(),
            stack_pointer_escaped: false,
        }
    }
}

#[cfg(test)]
mod jointests {
    use super::*;

    #[test]
    fn join_works_both_ways() {
        let map_a = LocValueMap::from_iter([
            (RVRegister::X1, Value::Const(1)),
            (RVRegister::X2, Value::Const(2)),
            (RVRegister::X3, Value::Const(3)),
        ]);
        let map_b = LocValueMap::from_iter([(RVRegister::X1, Value::Const(1))]);
        let mut tmp_map_a = map_a.clone();
        tmp_map_a.join(&map_b);
        assert_eq!(tmp_map_a, map_a);
        assert_eq!(tmp_map_a.to_string(), "ra => 1;sp => 2;gp => 3;");
        let mut tmp_map_b = map_b.clone();
        tmp_map_b.join(&map_a);
        assert_eq!(tmp_map_b, map_a);
        assert_eq!(tmp_map_b.to_string(), "ra => 1;sp => 2;gp => 3;");
    }

    #[test]
    fn join_keeps_an_escaped_stack_pointer_from_either_side() {
        let mut escaped = LocValueMap::new();
        escaped.mark_stack_pointer_escaped();
        let kept = LocValueMap::new();
        assert_eq!(kept.untracked_memory_value(), Value::UnknownConst);

        let mut joined = kept.clone();
        joined.join(&escaped);
        assert_eq!(joined.untracked_memory_value(), Value::Unknown);
        escaped.join(&kept);
        assert_eq!(escaped.untracked_memory_value(), Value::Unknown);
    }

    #[test]
    fn join_combines_registers_set_in_both() {
        let mut map_a = LocValueMap::from_iter([
            (RVRegister::X1, Value::Const(1)),
            (RVRegister::X2, Value::Const(2)),
        ]);
        let map_b = LocValueMap::from_iter([
            (RVRegister::X1, Value::Const(1)),
            (RVRegister::X2, Value::Const(3)),
            (RVRegister::X3, Value::Unknown),
        ]);
        map_a.join(&map_b);
        assert_eq!(map_a.to_string(), "ra => 1;sp => Tc;gp => T;");
    }
}
