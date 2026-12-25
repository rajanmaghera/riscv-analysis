use crate::{
    cfg::{Cfg, CfgNode, Function, RegisterSet},
    parser::InstructionProperties,
    passes::{CfgError, EdgesBuilt, FunctionsMarked, GenerationPass},
};
use std::collections::HashSet;
use std::{rc::Rc, vec};

struct MarkData {
    pub written_registers: RegisterSet,
    pub instructions: Vec<Rc<CfgNode>>,
    pub returns: HashSet<Rc<CfgNode>>,
}

pub struct FunctionMarkupPass;

impl FunctionMarkupPass {
    fn mark_reachable(cfg: &Cfg, entry: &Rc<CfgNode>, func: &Rc<Function>) -> MarkData {
        let mut written_registers = RegisterSet::new();
        let mut returns = HashSet::new();
        let mut instructions = Vec::new();

        for node in cfg.iter_breadth_first(entry) {
            instructions.push(Rc::clone(node));
            node.insert_function(Rc::clone(func));

            for dest in node.writes_to() {
                written_registers |= dest.get_cloned();
            }

            if node.is_function_return() {
                returns.insert(Rc::clone(node));
            }
        }

        MarkData {
            written_registers,
            instructions,
            returns,
        }
    }

    /// Recollect the exits of every function from the available values.
    ///
    /// A `jr` through a copy of the entry `ra` is only known to be a return
    /// after the available value analysis has run, so this must be called
    /// after it. The nodes of each function do not change, since such a jump
    /// has no successors either way.
    pub(crate) fn update_exits(cfg: &Cfg) {
        for func in cfg.get_all_functions() {
            let exits = func
                .nodes()
                .iter()
                .filter(|node| node.is_function_return())
                .cloned()
                .collect();
            #[allow(unused_must_use)]
            func.set_exits(exits);
        }
    }
}

impl GenerationPass for FunctionMarkupPass {
    type Input = EdgesBuilt;
    type Output = FunctionsMarked;

    fn run(EdgesBuilt(mut cfg): EdgesBuilt) -> Result<FunctionsMarked, Box<CfgError>> {
        Self::mark_functions(&mut cfg);
        Ok(FunctionsMarked(cfg))
    }
}

impl FunctionMarkupPass {
    pub(crate) fn mark_functions(cfg: &mut Cfg) {
        // This pass is run again whenever new edges are found. Each run creates
        // new functions, so remove the ones from a previous run first.
        cfg.clear_functions();
        Self::create_functions(cfg);
        Self::mark_call_sites(cfg);
    }

    fn create_functions(cfg: &mut Cfg) {
        let mut functions_to_insert = Vec::new();
        for entry in cfg.clone().iter_source() {
            if !entry.is_function_entry() {
                continue;
            }

            let labels = entry.labels().iter().cloned().collect::<Vec<_>>();

            let func = Rc::new(Function::new(labels.clone(), vec![], Rc::clone(entry)));

            for label in &labels {
                functions_to_insert.push((label.clone(), Rc::clone(&func)));
            }

            let data = Self::mark_reachable(cfg, entry, &func);
            #[allow(unused_must_use)]
            func.set_defs(data.written_registers);
            #[allow(unused_must_use)]
            func.set_nodes(data.instructions);
            #[allow(unused_must_use)]
            func.set_exits(data.returns);
        }

        for (label, func) in functions_to_insert {
            cfg.insert_function(label, func);
        }
    }

    fn mark_call_sites(cfg: &mut Cfg) {
        let mut functions_to_call_sites = Vec::new();
        for node in cfg.iter_source() {
            if let Some((func, _)) = node.calls_to_from_cfg(cfg) {
                functions_to_call_sites.push((func, Rc::clone(node)));
            }
        }

        for (func, call_site) in functions_to_call_sites {
            cfg.insert_call_site(&func, call_site);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};
    use std::rc::Rc;

    use crate::cfg::{Cfg, Function};
    use crate::parser::{ProgramEntryType, RVStringParser};
    use crate::passes::{DiagnosticLocation, Manager};

    /// Generate the complete CFG from an input string.
    fn gen_cfg(input: &str) -> Cfg {
        let parser_output = RVStringParser::parse_from_text(input);
        assert_eq!(parser_output.errors.len(), 0);
        Manager::gen_full_cfg(&parser_output, None, &ProgramEntryType::FirstInstruction).unwrap()
    }

    /// Map string labels to functions.
    fn function_map(cfg: &Cfg) -> HashMap<String, Rc<Function>> {
        cfg.get_all_functions()
            .flat_map(|x| {
                x.labels()
                    .iter()
                    .map(|label| (label.to_string(), Rc::clone(x)))
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// Get the textual representation of the instructions in a function, as a
    /// set: nodes cannot yet be ordered by location.
    fn function_tokens(func: &Rc<Function>) -> HashSet<String> {
        let mut nodes = HashSet::new();
        for node in func.nodes().iter() {
            nodes.insert(node.raw_text());
        }
        nodes
    }

    #[test]
    fn label_never_called_is_not_a_function() {
        let input = "\
            main:                       \n\
                li      a0, 1234        \n\
                li      a7, 0           \n\
                ecall                   \n\
                addi    a7, zero, 10    \n\
                ecall                   \n";

        let cfg = gen_cfg(input);
        let funcs = function_map(&cfg);

        assert_eq!(funcs.len(), 0);

        for node in cfg.iter_source() {
            assert_eq!(node.functions().len(), 0);
        }
    }

    #[test]
    fn single_function() {
        let input = "\
            main:                       \n\
                jal     fn_a            \n\
                addi    a7, zero, 10    \n\
                ecall                   \n\
            fn_a:                       \n\
                lw      a1, 0(sp)       \n\
                mul     a0, a0, a1      \n\
                ret                     \n";

        let cfg = gen_cfg(input);
        let funcs = function_map(&cfg);

        assert_eq!(funcs.len(), 1);
        assert_eq!(funcs["fn_a"].labels().len(), 1);

        for node in funcs["fn_a"].nodes().iter() {
            assert_eq!(node.functions().len(), 1);
        }

        let nodes = function_tokens(&funcs["fn_a"]);
        assert_eq!(
            nodes,
            HashSet::from([
                "lw      a1, 0(sp)".to_string(),
                "mul     a0, a0, a1".to_string(),
                "ret".to_string(),
            ])
        );
    }

    #[test]
    fn many_functions() {
        let input = "\
            main:                       \n\
                jal     fn_a            \n\
                jal     fn_b            \n\
                jal     fn_c            \n\
                addi    a7, zero, 10    \n\
                ecall                   \n\
            fn_a:                       \n\
                addi    a1, a0, 0       \n\
                ret                     \n\
            fn_b:                       \n\
                addi    a1, a0, 1       \n\
                ret                     \n\
            fn_c:                       \n\
                addi    a1, a0, 2       \n\
                ret                     \n";

        let cfg = gen_cfg(input);
        let funcs = function_map(&cfg);

        assert_eq!(funcs.len(), 3);
        let fn_a = function_tokens(&funcs["fn_a"]);
        let fn_b = function_tokens(&funcs["fn_b"]);
        let fn_c = function_tokens(&funcs["fn_c"]);

        assert_eq!(
            fn_a,
            HashSet::from(["addi    a1, a0, 0".to_string(), "ret".to_string(),])
        );
        assert_eq!(
            fn_b,
            HashSet::from(["addi    a1, a0, 1".to_string(), "ret".to_string(),])
        );
        assert_eq!(
            fn_c,
            HashSet::from(["addi    a1, a0, 2".to_string(), "ret".to_string()])
        );
    }

    #[test]
    fn overlapping_functions() {
        let input = "\
            main:                       \n\
                jal     fn_a            \n\
                jal     fn_b            \n\
                addi    a7, zero, 10    \n\
                ecall                   \n\
            fn_a:                       \n\
                addi    a1, a0, 0       \n\
                addi    a1, a0, 1       \n\
            fn_b:                       \n\
                addi    a1, a0, 2       \n\
                ret                     \n";

        let cfg = gen_cfg(input);
        let funcs = function_map(&cfg);

        assert_eq!(funcs.len(), 2);
        let fn_a = function_tokens(&funcs["fn_a"]);
        let fn_b = function_tokens(&funcs["fn_b"]);

        assert_eq!(
            fn_a,
            HashSet::from([
                // Insructions after label `fn_a` & `fn_b`
                "addi    a1, a0, 0".to_string(),
                "addi    a1, a0, 1".to_string(),
                "addi    a1, a0, 2".to_string(),
                "ret".to_string(),
            ])
        );
        assert_eq!(
            fn_b,
            HashSet::from(["addi    a1, a0, 2".to_string(), "ret".to_string()])
        );

        for nodes in funcs["fn_b"].nodes().iter() {
            assert_eq!(nodes.functions().len(), 2);
        }
    }

    #[test]
    fn interleaved_functions_share_no_code() {
        let input = "\
            main:                       \n\
                jal     fn_a            \n\
                jal     fn_b            \n\
                addi    a7, zero, 10    \n\
                ecall                   \n\
            fn_a:                       \n\
                addi    a1, a0, 0       \n\
                j       fn_a_rest       \n\
            fn_b:                       \n\
                addi    a1, a0, 1       \n\
                ret                     \n\
            fn_a_rest:                  \n\
                addi    a1, a0, 2       \n\
                ret                     \n";

        let cfg = gen_cfg(input);
        let funcs = function_map(&cfg);

        assert_eq!(funcs.len(), 2);
        let fn_a = function_tokens(&funcs["fn_a"]);
        let fn_b = function_tokens(&funcs["fn_b"]);

        assert_eq!(
            fn_a,
            HashSet::from([
                "addi    a1, a0, 0".to_string(),
                "j       fn_a_rest".to_string(),
                "addi    a1, a0, 2".to_string(),
                "ret".to_string(),
            ])
        );
        assert_eq!(
            fn_b,
            HashSet::from(["addi    a1, a0, 1".to_string(), "ret".to_string(),])
        );

        for node in funcs["fn_a"].nodes().iter() {
            assert_eq!(node.functions().len(), 1);
        }
        for node in funcs["fn_b"].nodes().iter() {
            assert_eq!(node.functions().len(), 1);
        }
    }

    #[test]
    fn marking_again_after_edge_promotion_keeps_one_function() {
        // The print ecall does not exit, so its provisional edge is promoted
        // and this pass runs again.
        let input = "\
            main:                       \n\
                jal     fn_a            \n\
                li      a7, 1           \n\
                ecall                   \n\
                li      a7, 10          \n\
                ecall                   \n\
            fn_a:                       \n\
                li      a0, 5           \n\
                ret                     \n";

        let cfg = gen_cfg(input);

        assert_eq!(cfg.get_all_functions().count(), 1);
        let funcs = function_map(&cfg);
        for node in funcs["fn_a"].nodes().iter() {
            assert_eq!(node.functions().len(), 1);
            assert!(Rc::ptr_eq(
                node.functions().iter().next().unwrap(),
                &funcs["fn_a"]
            ));
        }
    }

    /// Get the textual representation of the exits of a function.
    fn exit_tokens(func: &Rc<Function>) -> HashSet<String> {
        func.exits().iter().map(|node| node.raw_text()).collect()
    }

    #[test]
    fn jump_through_copy_of_ra_is_exit() {
        let input = "\
            main:                       \n\
                jal     fn_a            \n\
                jal     fn_b            \n\
                addi    a7, zero, 10    \n\
                ecall                   \n\
            fn_a:                       \n\
                mv      t0, ra          \n\
                jr      t0              \n\
            fn_b:                       \n\
                mv      s1, ra          \n\
                jal     fn_a            \n\
                jalr    zero, 0(s1)     \n";

        let cfg = gen_cfg(input);
        let funcs = function_map(&cfg);

        assert_eq!(
            exit_tokens(&funcs["fn_a"]),
            HashSet::from(["jr      t0".to_string()])
        );
        // s1 is callee saved, so it still holds the entry ra after the call
        assert_eq!(
            exit_tokens(&funcs["fn_b"]),
            HashSet::from(["jalr    zero, 0(s1)".to_string()])
        );
    }

    #[test]
    fn jump_through_other_value_is_not_exit() {
        let input = "\
            main:                       \n\
                jal     fn_a            \n\
                jal     fn_b            \n\
                addi    a7, zero, 10    \n\
                ecall                   \n\
            fn_a:                       \n\
                la      t0, fn_a_rest   \n\
                jr      t0              \n\
            fn_a_rest:                  \n\
                ret                     \n\
            fn_b:                       \n\
                mv      t0, ra          \n\
                jal     fn_a            \n\
                jr      t0              \n";

        let cfg = gen_cfg(input);
        let funcs = function_map(&cfg);

        // A jump to an address is not a return
        assert!(exit_tokens(&funcs["fn_a"]).is_empty());
        // t0 is caller saved, so the call clobbers the copy of ra
        assert!(exit_tokens(&funcs["fn_b"]).is_empty());
    }
}
