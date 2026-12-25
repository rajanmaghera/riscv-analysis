use crate::analysis::assumptions::{assumed, Assumption};
use crate::analysis::{LocValueMap, Location, MemoryRangeMap, Value};
use crate::cfg::MathOp;
use crate::parser::{Csr, CsrI, FloatKind, RVInst, RVInstructionNode, StoreType};

fn is_identity_on_right_side(op: &MathOp, y: i32) -> bool {
    match op {
        MathOp::And => y == -1,
        MathOp::Add
        | MathOp::Sub
        | MathOp::Or
        | MathOp::Xor
        | MathOp::Sll
        | MathOp::Srl
        | MathOp::Sra => y == 0,
        MathOp::Mul | MathOp::Div | MathOp::Divu => y == 1,
        _ => false,
    }
}

fn is_identity_on_left_side(op: &MathOp, x: i32) -> bool {
    match op {
        MathOp::And => x == -1,
        MathOp::Add | MathOp::Or | MathOp::Xor => x == 0,
        MathOp::Mul => x == 1,
        _ => false,
    }
}

fn operate_arithmetic_on_value_types(op: &MathOp, a: Value, b: Value) -> Value {
    match (a, b) {
        (Value::Undefined, _) | (_, Value::Undefined) => Value::Undefined,
        (Value::Unknown, _) | (_, Value::Unknown) => Value::Unknown,
        (Value::Const(x), Value::Const(y)) => Value::Const(op.operate(x, y)),
        (Value::InitialStackPointer(x), Value::Const(y)) => match op {
            MathOp::Add | MathOp::Sub => Value::InitialStackPointer(op.operate(x, y)),
            _ if is_identity_on_right_side(op, y) => Value::InitialStackPointer(x),
            _ => Value::Unknown,
        },
        (Value::Const(x), Value::InitialStackPointer(y)) => match op {
            MathOp::Add => Value::InitialStackPointer(op.operate(x, y)),
            _ if is_identity_on_left_side(op, x) => Value::InitialStackPointer(y),
            _ => Value::Unknown,
        },
        (Value::InitialStackPointer(x), Value::InitialStackPointer(y)) => match op {
            MathOp::Sub => Value::Const(op.operate(x, y)),
            MathOp::Xor if x == y => Value::Const(0),
            MathOp::And | MathOp::Or if x == y => Value::InitialStackPointer(x),
            MathOp::Div | MathOp::Divu if x == y => Value::Const(1),
            _ => Value::Unknown,
        },
        (Value::Initial(rx), Value::Initial(ry)) => match op {
            MathOp::Sub | MathOp::Xor if rx == ry => Value::Const(0),
            MathOp::And | MathOp::Or if rx == ry => Value::Initial(rx),
            MathOp::Div | MathOp::Divu if rx == ry => Value::Const(1),
            _ => Value::UnknownConst,
        },
        (Value::Initial(rx), Value::Const(y)) => match op {
            _ if is_identity_on_right_side(op, y) => Value::Initial(rx),
            _ => Value::UnknownConst,
        },
        (Value::Const(x), Value::Initial(ry)) => match op {
            _ if is_identity_on_left_side(op, x) => Value::Initial(ry),
            _ => Value::UnknownConst,
        },
        #[allow(clippy::match_same_arms)]
        (Value::InitialStackPointer(_), _) | (_, Value::InitialStackPointer(_)) => Value::Unknown,
        (Value::UnknownConst, _) | (_, Value::UnknownConst) => Value::UnknownConst,
    }
}

fn may_leave_the_tracked_stack(address: Value, imm: Option<i32>) -> bool {
    match address {
        Value::Undefined => false,
        Value::InitialStackPointer(_) => imm.is_none(),
        Value::Unknown | Value::UnknownConst | Value::Initial(_) | Value::Const(_) => true,
    }
}

/// Symbolic execution function.
///
/// This execution function is independent of calling conventions; it only does what the
/// execution of the instruction actually does. This MUST be a monotonic function.
#[allow(clippy::too_many_lines)]
pub fn symbolically_execute(map: &mut LocValueMap, instruction: &RVInstructionNode) {
    match instruction {
        RVInstructionNode::Arith(arith) => {
            let a = map.get(&Location::Register(*arith.rs1.get()));
            let b = map.get(&Location::Register(*arith.rs2.get()));
            let output = arithmetic_result(instruction, a, b);
            map.insert(&Location::Register(*arith.rd.get()), output);
        }
        RVInstructionNode::IArith(iarith) => {
            let a = map.get(&Location::Register(*iarith.rs1.get()));
            let b = if let Some(imm) = iarith.imm.get().value() {
                Value::Const(imm)
            } else {
                Value::UnknownConst
            };
            let output = if instruction.inst() == RVInst::Lui {
                b
            } else {
                arithmetic_result(instruction, a, b)
            };

            map.insert(&Location::Register(*iarith.rd.get()), output);
        }
        RVInstructionNode::JumpLink(jump_link) => {
            map.insert(
                &Location::Register(*jump_link.rd.get()),
                Value::UnknownConst,
            );
        }
        RVInstructionNode::JumpLinkR(jump_link_r) => map.insert(
            &Location::Register(*jump_link_r.rd.get()),
            Value::UnknownConst,
        ),
        RVInstructionNode::Basic(_) | RVInstructionNode::Branch(_) => {}
        RVInstructionNode::Store(store) => {
            let address = map.get(&Location::Register(*store.rs1.get()));
            let value = map.get(&Location::Register(*store.rs2.get()));
            if *store.inst.get() == StoreType::Sw
                && may_leave_the_tracked_stack(address, store.imm.value())
                && matches!(value, Value::Unknown | Value::InitialStackPointer(_))
            {
                map.mark_stack_pointer_escaped();
            }
            match (address, store.imm.value()) {
                (Value::Unknown, _) | (_, None) => {
                    if assumed(Assumption::UnknownStoreClobbersStack) {
                        map.join_memory_range_into_stack(i32::MIN..i32::MAX, value);
                    }
                }
                (Value::InitialStackPointer(x), Some(imm)) => {
                    let offset = x + imm;
                    if offset % 4 == 0 {
                        map.insert(&Location::StackPointerOffset32(offset), value);
                    } else {
                        // The stack is tracked in 4-byte words. A store that is not
                        // word-aligned (e.g. `sb` to an odd offset, or any store once
                        // sp is misaligned) partially overwrites every word it
                        // touches, so those words become unknown.
                        let width = match store.inst.get() {
                            StoreType::Sb => 1,
                            StoreType::Sh => 2,
                            StoreType::Sw => 4,
                        };
                        map.insert_memory_range_into_stack(
                            MemoryRangeMap::align_down(offset)
                                ..MemoryRangeMap::align_up(offset + width),
                            Value::UnknownConst,
                        );
                    }
                }
                (Value::Undefined, _) => {
                    map.insert_memory_range_into_stack(i32::MIN..i32::MAX, Value::Undefined);
                }
                (Value::Const(_) | Value::Initial(_) | Value::UnknownConst, _) => {}
            }
        }
        RVInstructionNode::Load(load) => {
            let address = map.get(&Location::Register(*load.rs1.get()));
            let value = match (address, load.imm.value()) {
                (Value::Unknown, _) | (Value::InitialStackPointer(_), None) => {
                    map.any_memory_value()
                }
                (Value::InitialStackPointer(x), Some(imm)) => {
                    map.get(&Location::StackPointerOffset32(x + imm))
                }
                (Value::Initial(_) | Value::Const(_) | Value::UnknownConst, _) => {
                    map.untracked_memory_value()
                }
                (Value::Undefined, _) => Value::Undefined,
            };
            map.insert(&Location::Register(*load.rd.get()), value);
        }
        RVInstructionNode::LoadAddr(load_addr) => {
            map.insert(
                &Location::Register(*load_addr.rd.get()),
                Value::UnknownConst,
            );
        }
        RVInstructionNode::Float(float) => match float.kind {
            FloatKind::ToInt => {
                if let Some(rd) = &float.rd {
                    map.insert(&Location::Register(*rd.get()), Value::UnknownConst);
                }
            }
            FloatKind::Store => {
                // The stored floating-point value is not tracked, but it is a
                // defined value that replaces whatever was in that memory.
                let (Some(rs1), Some(imm)) = (&float.rs1, &float.imm) else {
                    return;
                };
                let address = map.get(&Location::Register(*rs1.get()));
                match (address, imm.value()) {
                    (Value::Unknown, _) | (_, None) => {
                        if assumed(Assumption::UnknownStoreClobbersStack) {
                            map.join_memory_range_into_stack(
                                i32::MIN..i32::MAX,
                                Value::UnknownConst,
                            );
                        }
                    }
                    (Value::InitialStackPointer(x), Some(imm)) => {
                        let offset = x + imm;
                        map.insert_memory_range_into_stack(
                            MemoryRangeMap::align_down(offset)
                                ..MemoryRangeMap::align_up(offset + float.width),
                            Value::UnknownConst,
                        );
                    }
                    (Value::Undefined, _) => {
                        map.insert_memory_range_into_stack(i32::MIN..i32::MAX, Value::Undefined);
                    }
                    (Value::Const(_) | Value::Initial(_) | Value::UnknownConst, _) => {}
                }
            }
            FloatKind::Load | FloatKind::FromInt | FloatKind::Compute => {}
        },
        RVInstructionNode::Csr(Csr { rd, .. }) | RVInstructionNode::CsrI(CsrI { rd, .. }) => {
            map.insert(&Location::Register(*rd.get()), Value::UnknownConst);
        }
    }
}

fn arithmetic_result(instruction: &RVInstructionNode, a: Value, b: Value) -> Value {
    instruction
        .inst()
        .math_op()
        .map_or(Value::UnknownConst, |op| {
            operate_arithmetic_on_value_types(&op, a, b)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::{RVRegister, RVStringParser};

    fn execute_from(mut map: LocValueMap, text: &str) -> LocValueMap {
        let parser_output = RVStringParser::parse_from_text(text);
        assert!(parser_output.errors.is_empty());
        for node in &parser_output.nodes {
            symbolically_execute(&mut map, node);
        }
        map
    }

    fn execute(text: &str) -> LocValueMap {
        execute_from(LocValueMap::new(), text)
    }

    fn execute_from_function_entry(text: &str) -> LocValueMap {
        let mut map = LocValueMap::new();
        map.insert(
            &Location::Register(RVRegister::X8),
            Value::Initial(RVRegister::X8),
        );
        map.insert(
            &Location::Register(RVRegister::X2),
            Value::InitialStackPointer(0),
        );
        execute_from(map, text)
    }

    fn execute_with_stack_pointer(text: &str) -> LocValueMap {
        let mut map = LocValueMap::new();
        map.insert(
            &Location::Register(RVRegister::stack_pointer()),
            Value::InitialStackPointer(0),
        );
        execute_from(map, text)
    }

    #[test]
    fn store_through_an_escaped_stack_pointer_clobbers_the_stack() {
        let map = execute_with_stack_pointer(
            "li t0, 0x1000\nli t1, 7\nli t2, 9\nsw t1, 0(sp)\nsw sp, 0(t0)\n\
             lw t3, 0(t0)\nsw t2, 0(t3)\n",
        );
        assert_eq!(
            map.get(&Location::Register(RVRegister::X28)),
            Value::Unknown
        );
        assert_eq!(
            map.get(&Location::StackPointerOffset32(0)),
            Value::UnknownConst
        );
    }

    #[test]
    fn only_a_whole_word_lets_the_stack_pointer_escape() {
        for (store, loaded) in [
            ("sb", Value::UnknownConst),
            ("sh", Value::UnknownConst),
            ("sw", Value::Unknown),
        ] {
            let map = execute_with_stack_pointer(&format!(
                "li t0, 0x1000\n{store} sp, 0(t0)\nlw t3, 0(t0)\n"
            ));
            assert_eq!(
                map.get(&Location::Register(RVRegister::X28)),
                loaded,
                "{store}"
            );
        }
    }

    #[test]
    fn load_through_a_symbol_offset_is_not_a_stack_address() {
        let map = execute_with_stack_pointer("lui t0, %hi(count)\nlw t3, %lo(count)(t0)\n");
        assert_eq!(
            map.get(&Location::Register(RVRegister::X28)),
            Value::UnknownConst
        );
    }

    #[test]
    fn load_from_an_unknown_stack_slot_is_a_stack_address_only_if_a_slot_holds_one() {
        let load = "andi t0, sp, -16\nlw t3, 0(t0)\n";
        let without = execute_with_stack_pointer(&format!("sw zero, 0(sp)\n{load}"));
        assert_eq!(
            without.get(&Location::Register(RVRegister::X28)),
            Value::UnknownConst
        );
        let with = execute_with_stack_pointer(&format!("sw zero, 0(sp)\nsw sp, 4(sp)\n{load}"));
        assert_eq!(
            with.get(&Location::Register(RVRegister::X28)),
            Value::Unknown
        );
    }

    #[test]
    fn stack_pointer_kept_on_the_stack_does_not_escape() {
        let map = execute_with_stack_pointer(
            "li t0, 0x1000\nli t1, 7\nsw t1, 0(sp)\nsw sp, 4(sp)\n\
             lw t3, 0(t0)\nsw t0, 0(t3)\n",
        );
        assert_eq!(
            map.get(&Location::Register(RVRegister::X28)),
            Value::UnknownConst
        );
        assert_eq!(map.get(&Location::StackPointerOffset32(0)), Value::Const(7));
    }

    #[test]
    fn lui_loads_the_immediate_into_the_upper_bits() {
        let map = execute("lui a0, 1\nlui a1, 0x12345\n");
        assert_eq!(
            map.get(&Location::Register(RVRegister::X10)),
            Value::Const(0x1000)
        );
        assert_eq!(
            map.get(&Location::Register(RVRegister::X11)),
            Value::Const(0x1234_5000)
        );
    }

    #[test]
    fn lui_then_addi_builds_a_full_constant() {
        let map = execute("lui a0, 0x12345\naddi a0, a0, 0x678\n");
        assert_eq!(
            map.get(&Location::Register(RVRegister::X10)),
            Value::Const(0x1234_5678)
        );
    }

    #[test]
    fn auipc_result_is_an_unknown_constant() {
        let map = execute("li a0, 5\nauipc a0, 1\nauipc a1, 0x12345\n");
        for reg in [RVRegister::X10, RVRegister::X11] {
            assert_eq!(map.get(&Location::Register(reg)), Value::UnknownConst);
        }
    }

    #[test]
    fn operations_that_keep_a_register_keep_its_initial_value() {
        for text in [
            "li t1, -1\nand s0, s0, t1\n",
            "li t1, -1\nand s0, t1, s0\n",
            "or s0, s0, zero\n",
            "or s0, zero, s0\n",
            "xor s0, s0, zero\n",
            "xor s0, zero, s0\n",
            "add s0, s0, zero\n",
            "add s0, zero, s0\n",
            "sub s0, s0, zero\n",
            "sll s0, s0, zero\n",
            "srl s0, s0, zero\n",
            "sra s0, s0, zero\n",
            "li t1, 1\nmul s0, s0, t1\n",
            "li t1, 1\nmul s0, t1, s0\n",
            "li t1, 1\ndiv s0, s0, t1\n",
            "li t1, 1\ndivu s0, s0, t1\n",
            "and s0, s0, s0\n",
            "or s0, s0, s0\n",
        ] {
            assert_eq!(
                execute_from_function_entry(text).get(&Location::Register(RVRegister::X8)),
                Value::Initial(RVRegister::X8),
                "{text}"
            );
        }
    }

    #[test]
    fn operations_that_change_a_register_lose_its_initial_value() {
        for text in [
            "li t1, 0x7fffffff\nand s0, s0, t1\n",
            "li t1, 0x7fffffff\nand s0, t1, s0\n",
            "li t1, -2147483648\nand s0, s0, t1\n",
            "li t1, 0x7fffffff\nor s0, s0, t1\n",
            "li t1, 0x7fffffff\nor s0, t1, s0\n",
            "sub s0, zero, s0\n",
            "sll s0, zero, s0\n",
            "srl s0, zero, s0\n",
            "sra s0, zero, s0\n",
            "li t1, 1\nmulh s0, s0, t1\n",
            "li t1, 1\nmulh s0, t1, s0\n",
            "li t1, 1\nmulhu s0, s0, t1\n",
            "li t1, 1\nmulhu s0, t1, s0\n",
            "li t1, 1\nmulhsu s0, s0, t1\n",
            "li t1, 1\nmulhsu s0, t1, s0\n",
            "li t1, 1\ndiv s0, t1, s0\n",
        ] {
            assert_eq!(
                execute_from_function_entry(text).get(&Location::Register(RVRegister::X8)),
                Value::UnknownConst,
                "{text}"
            );
        }
    }

    #[test]
    fn xor_of_a_register_with_itself_is_zero() {
        for (text, register) in [
            ("xor s0, s0, s0\n", RVRegister::X8),
            ("xor t0, sp, sp\n", RVRegister::X5),
        ] {
            assert_eq!(
                execute_from_function_entry(text).get(&Location::Register(register)),
                Value::Const(0),
                "{text}"
            );
        }
    }

    #[test]
    fn word_instructions_compute_like_their_32_bit_versions() {
        let map = execute(
            "li t0, -8\nli t1, 2\naddiw a0, t0, 3\naddw a1, t0, t0\nslliw a2, t0, 1\n\
             sllw a3, t0, t1\nsrliw a4, t0, 28\nsrlw a5, t0, t1\nsraiw a6, t0, 1\n\
             sraw a7, t0, t1\n",
        );
        let expected = [
            (RVRegister::X10, -5),
            (RVRegister::X11, -16),
            (RVRegister::X12, -16),
            (RVRegister::X13, -32),
            (RVRegister::X14, 0xf),
            (RVRegister::X15, 0x3fff_fffe),
            (RVRegister::X16, -4),
            (RVRegister::X17, -2),
        ];
        for (reg, value) in expected {
            assert_eq!(
                map.get(&Location::Register(reg)),
                Value::Const(value),
                "{reg}"
            );
        }
    }
}
