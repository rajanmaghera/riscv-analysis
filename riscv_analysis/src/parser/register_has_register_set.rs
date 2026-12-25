use crate::{cfg::RegisterSet, parser::RVRegister};
use RVRegister::{
    X0, X1, X10, X11, X12, X13, X14, X15, X16, X17, X18, X19, X2, X20, X21, X22, X23, X24, X25,
    X26, X27, X28, X29, X3, X30, X31, X4, X5, X6, X7, X8, X9,
};

use super::HasRegisterSets;

thread_local! {
    static PSABI_RESULTS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether only a0-a1 hold function results (the psABI), instead of a0-a7 (the default).
/// Per thread, like the assumptions: `rva lint` sets it once per file.
#[must_use]
pub fn psabi_results() -> bool {
    PSABI_RESULTS.with(std::cell::Cell::get)
}

/// Set whether only a0-a1 hold function results.
pub fn set_psabi_results(on: bool) {
    PSABI_RESULTS.with(|c| c.set(on));
}

const PROGRAM_ARGS: RegisterSet = RegisterSet::from_registers(&[X10, X11]);
const TEMPORARY: RegisterSet = RegisterSet::from_registers(&[X5, X6, X7, X28, X29, X30, X31]);
const ARGUMENT: RegisterSet =
    RegisterSet::from_registers(&[X10, X11, X12, X13, X14, X15, X16, X17]);
const PSABI_RETURN: RegisterSet = RegisterSet::from_registers(&[X10, X11]);
const ALL_WRITABLE: RegisterSet = RegisterSet::from_registers(&[
    X1, X2, X3, X4, X5, X6, X7, X8, X9, X10, X11, X12, X13, X14, X15, X16, X17, X18, X19, X20, X21,
    X22, X23, X24, X25, X26, X27, X28, X29, X30, X31,
]);
const SAVED: RegisterSet =
    RegisterSet::from_registers(&[X8, X9, X18, X19, X20, X21, X22, X23, X24, X25, X26, X27]);
const SP_RA: RegisterSet = RegisterSet::from_registers(&[X2, X1]);
const CALLER_SAVED: RegisterSet = TEMPORARY.union(ARGUMENT);
const CONST_ZERO: RegisterSet = RegisterSet::from_register(X0);
const CALLEE_SAVED: RegisterSet = SAVED.union(SP_RA);
const ECALL_ALWAYS_ARGUMENT: RegisterSet = RegisterSet::from_register(RVRegister::ecall_type());

impl HasRegisterSets for RVRegister {
    fn program_args_set() -> RegisterSet {
        PROGRAM_ARGS
    }

    fn temporary_set() -> RegisterSet {
        TEMPORARY
    }

    fn argument_set() -> RegisterSet {
        ARGUMENT
    }

    fn return_set() -> RegisterSet {
        if psabi_results() {
            PSABI_RETURN
        } else {
            ARGUMENT
        }
    }

    fn all_writable_set() -> RegisterSet {
        ALL_WRITABLE
    }

    fn saved_set() -> RegisterSet {
        SAVED
    }

    fn sp_ra_set() -> RegisterSet {
        SP_RA
    }

    fn caller_saved_set() -> RegisterSet {
        CALLER_SAVED
    }

    fn const_zero_set() -> RegisterSet {
        CONST_ZERO
    }

    fn callee_saved_set() -> RegisterSet {
        CALLEE_SAVED
    }

    fn ecall_always_argument_set() -> RegisterSet {
        ECALL_ALWAYS_ARGUMENT
    }
}

impl RVRegister {}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(set: RegisterSet) -> String {
        set.iter()
            .map(|r| r.to_string())
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn fixed_sets_hold_the_expected_registers() {
        let cases = [
            (RVRegister::program_args_set(), "a0 a1"),
            (RVRegister::temporary_set(), "t0 t1 t2 t3 t4 t5 t6"),
            (RVRegister::argument_set(), "a0 a1 a2 a3 a4 a5 a6 a7"),
            (
                RVRegister::all_writable_set(),
                "ra sp gp tp t0 t1 t2 s0 s1 a0 a1 a2 a3 a4 a5 a6 a7 \
                 s2 s3 s4 s5 s6 s7 s8 s9 s10 s11 t3 t4 t5 t6",
            ),
            (
                RVRegister::saved_set(),
                "s0 s1 s2 s3 s4 s5 s6 s7 s8 s9 s10 s11",
            ),
            (RVRegister::sp_ra_set(), "ra sp"),
            (
                RVRegister::caller_saved_set(),
                "t0 t1 t2 a0 a1 a2 a3 a4 a5 a6 a7 t3 t4 t5 t6",
            ),
            (
                RVRegister::callee_saved_set(),
                "ra sp s0 s1 s2 s3 s4 s5 s6 s7 s8 s9 s10 s11",
            ),
            (RVRegister::const_zero_set(), "zero"),
            (RVRegister::ecall_always_argument_set(), "a7"),
            (
                RVRegister::all(),
                "zero ra sp gp tp t0 t1 t2 s0 s1 a0 a1 a2 a3 a4 a5 a6 a7 \
                 s2 s3 s4 s5 s6 s7 s8 s9 s10 s11 t3 t4 t5 t6",
            ),
        ];
        for (set, expected) in cases {
            assert_eq!(names(set), expected);
        }
    }

    #[test]
    fn return_set_follows_the_psabi_setting() {
        let before = psabi_results();
        set_psabi_results(false);
        assert_eq!(names(RVRegister::return_set()), "a0 a1 a2 a3 a4 a5 a6 a7");
        set_psabi_results(true);
        assert_eq!(names(RVRegister::return_set()), "a0 a1");
        set_psabi_results(before);
    }
}
