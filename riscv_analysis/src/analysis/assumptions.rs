//! Assumptions the analysis makes about code it cannot see.
//!
//! Each one can be turned off to measure what it contributes (an ablation). They are on by
//! default, and the analysis is only sound for the calling convention with all of them on.
//!
//! The setting is per thread: `rva lint` sets it once before it analyses a file, and tests
//! that change it cannot affect tests running on other threads.

use std::cell::Cell;

/// One assumption that can be turned off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Assumption {
    /// A call may overwrite any memory below the caller's sp.
    CallClobbersBelowSp,
    /// A store through an address the analysis does not know may overwrite any stack slot.
    UnknownStoreClobbersStack,
    /// `jalr` that writes ra is a call to an unknown function: it reads every argument
    /// register and clobbers every caller-saved register.
    IndirectCallIsCall,
    /// A jump through a register other than ra (an indirect tail call or jump table) reads
    /// every argument register.
    IndirectJumpReadsArguments,
}

impl Assumption {
    pub const ALL: [Assumption; 4] = [
        Assumption::CallClobbersBelowSp,
        Assumption::UnknownStoreClobbersStack,
        Assumption::IndirectCallIsCall,
        Assumption::IndirectJumpReadsArguments,
    ];

    /// The name used on the command line.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Assumption::CallClobbersBelowSp => "call-clobbers-below-sp",
            Assumption::UnknownStoreClobbersStack => "unknown-store-clobbers-stack",
            Assumption::IndirectCallIsCall => "indirect-call-is-call",
            Assumption::IndirectJumpReadsArguments => "indirect-jump-reads-arguments",
        }
    }

    #[must_use]
    pub fn from_name(name: &str) -> Option<Assumption> {
        Assumption::ALL.into_iter().find(|a| a.name() == name)
    }
}

/// Which assumptions are on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct Assumptions {
    call_clobbers_below_sp: bool,
    unknown_store_clobbers_stack: bool,
    indirect_call_is_call: bool,
    indirect_jump_reads_arguments: bool,
}

impl Default for Assumptions {
    fn default() -> Self {
        Self {
            call_clobbers_below_sp: true,
            unknown_store_clobbers_stack: true,
            indirect_call_is_call: true,
            indirect_jump_reads_arguments: true,
        }
    }
}

thread_local! {
    static CURRENT: Cell<Assumptions> = Cell::new(Assumptions::default());
}

impl Assumptions {
    /// All assumptions on, except `off`.
    #[must_use]
    pub fn without(off: impl IntoIterator<Item = Assumption>) -> Self {
        let mut assumptions = Self::default();
        for assumption in off {
            *assumptions.flag_mut(assumption) = false;
        }
        assumptions
    }

    fn flag_mut(&mut self, assumption: Assumption) -> &mut bool {
        match assumption {
            Assumption::CallClobbersBelowSp => &mut self.call_clobbers_below_sp,
            Assumption::UnknownStoreClobbersStack => &mut self.unknown_store_clobbers_stack,
            Assumption::IndirectCallIsCall => &mut self.indirect_call_is_call,
            Assumption::IndirectJumpReadsArguments => &mut self.indirect_jump_reads_arguments,
        }
    }

    /// Whether `assumption` is on.
    #[must_use]
    pub fn holds(self, assumption: Assumption) -> bool {
        match assumption {
            Assumption::CallClobbersBelowSp => self.call_clobbers_below_sp,
            Assumption::UnknownStoreClobbersStack => self.unknown_store_clobbers_stack,
            Assumption::IndirectCallIsCall => self.indirect_call_is_call,
            Assumption::IndirectJumpReadsArguments => self.indirect_jump_reads_arguments,
        }
    }

    /// The assumptions in effect on this thread.
    #[must_use]
    pub fn current() -> Self {
        CURRENT.with(Cell::get)
    }

    /// Use these assumptions on this thread from now on.
    pub fn set_current(self) {
        CURRENT.with(|current| current.set(self));
    }
}

/// Whether `assumption` is on for the analysis running on this thread.
#[must_use]
pub fn assumed(assumption: Assumption) -> bool {
    Assumptions::current().holds(assumption)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_on_by_default() {
        for a in Assumption::ALL {
            assert!(Assumptions::default().holds(a));
        }
    }

    #[test]
    fn names_round_trip() {
        for a in Assumption::ALL {
            assert_eq!(Assumption::from_name(a.name()), Some(a));
        }
    }

    #[test]
    fn without_turns_off_only_those() {
        let a = Assumptions::without([Assumption::IndirectCallIsCall]);
        assert!(!a.holds(Assumption::IndirectCallIsCall));
        assert!(a.holds(Assumption::CallClobbersBelowSp));
    }
}
