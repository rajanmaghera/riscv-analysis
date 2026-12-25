use crate::{
    cfg::Cfg,
    passes::{AssertionPass, DiagnosticLocation},
};
use std::rc::Rc;

/// Assert that `FunctionMarkupPass` annotated every function entry and exit.
///
/// This must be run after `FunctionMarkupPass::update_exits`, since the exits
/// of a function are not all known before then.
pub struct FunctionAssertionPass;

impl FunctionAssertionPass {
    fn assert_entries(cfg: &Cfg) {
        let mut entry_count = 0;
        for node in cfg.iter_source().filter(|node| node.is_function_entry()) {
            entry_count += 1;
            assert!(
                node.functions()
                    .iter()
                    .any(|func| Rc::ptr_eq(&func.entry(), node)),
                "internal error: function entry `{}` is not the entry of any function it belongs to",
                node.raw_text()
            );
        }

        let function_count = cfg.get_all_functions().count();
        assert!(
            entry_count == function_count,
            "internal error: found {entry_count} function entries for {function_count} functions"
        );
    }

    fn assert_exits(cfg: &Cfg) {
        for func in cfg.get_all_functions() {
            for exit in func.exits().iter() {
                assert!(
                    exit.is_function_return() && exit.functions().contains(func),
                    "internal error: exit `{}` of function `{}` is not a return in that function",
                    exit.raw_text(),
                    func.name()
                );
            }
        }

        for node in cfg.iter_source().filter(|node| node.is_function_return()) {
            for func in node.functions().iter() {
                assert!(
                    func.exits().contains(node),
                    "internal error: return `{}` is not an exit of its function `{}`",
                    node.raw_text(),
                    func.name()
                );
            }
        }
    }
}

impl AssertionPass for FunctionAssertionPass {
    fn run(cfg: &Cfg) {
        Self::assert_entries(cfg);
        Self::assert_exits(cfg);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::rc::Rc;

    use super::FunctionAssertionPass;
    use crate::cfg::{Cfg, Function};
    use crate::parser::{ProgramEntryType, RVStringParser};
    use crate::passes::{AssertionPass, Manager};

    const ONE_FUNCTION: &str = "\
        main:                       \n\
            jal     fn_a            \n\
            addi    a7, zero, 10    \n\
            ecall                   \n\
        fn_a:                       \n\
            mv      t0, ra          \n\
            beqz    a0, fn_a_other  \n\
            jr      t0              \n\
        fn_a_other:                 \n\
            ret                     \n";

    fn gen_cfg(input: &str) -> Cfg {
        let parser_output = RVStringParser::parse_from_text(input);
        assert_eq!(parser_output.errors.len(), 0);
        Manager::gen_full_cfg(&parser_output, None, &ProgramEntryType::FirstInstruction).unwrap()
    }

    fn only_function(cfg: &Cfg) -> Rc<Function> {
        assert_eq!(cfg.get_all_functions().count(), 1);
        Rc::clone(cfg.get_all_functions().next().unwrap())
    }

    #[test]
    fn function_with_many_exits() {
        let cfg = gen_cfg(ONE_FUNCTION);
        assert_eq!(only_function(&cfg).exits().len(), 2);
        FunctionAssertionPass::run(&cfg);
    }

    #[test]
    fn function_without_exit_and_return_outside_function() {
        let cfg = gen_cfg(
            "\
            main:                       \n\
                jal     fn_a            \n\
                ret                     \n\
            fn_a:                       \n\
                j       fn_a            \n",
        );
        assert!(only_function(&cfg).exits().is_empty());
        FunctionAssertionPass::run(&cfg);
    }

    #[test]
    fn functions_sharing_an_exit() {
        let cfg = gen_cfg(
            "\
            main:                       \n\
                jal     fn_a            \n\
                jal     fn_b            \n\
                addi    a7, zero, 10    \n\
                ecall                   \n\
            fn_a:                       \n\
                addi    a0, a0, 1       \n\
            fn_b:                       \n\
                addi    a0, a0, 2       \n\
                ret                     \n",
        );
        assert_eq!(cfg.get_all_functions().count(), 2);
        FunctionAssertionPass::run(&cfg);
    }

    #[test]
    #[should_panic(expected = "is not the entry of any function it belongs to")]
    fn entry_without_function() {
        let cfg = gen_cfg(ONE_FUNCTION);
        only_function(&cfg).entry().clear_functions();
        FunctionAssertionPass::run(&cfg);
    }

    #[test]
    #[should_panic(expected = "found 1 function entries for 2 functions")]
    fn more_functions_than_entries() {
        let mut cfg = gen_cfg(ONE_FUNCTION);
        let entry = only_function(&cfg).entry();
        let label = entry.labels().into_iter().next().unwrap();
        let extra = Function::new(vec![label.clone()], vec![], entry);
        cfg.insert_function(label, Rc::new(extra));
        FunctionAssertionPass::run(&cfg);
    }

    #[test]
    #[should_panic(expected = "is not a return in that function")]
    fn exit_without_function() {
        let cfg = gen_cfg(ONE_FUNCTION);
        for exit in only_function(&cfg).exits().iter() {
            exit.clear_functions();
        }
        FunctionAssertionPass::run(&cfg);
    }

    #[test]
    #[should_panic(expected = "is not an exit of its function `fn_a`")]
    fn return_missing_from_exits() {
        let cfg = gen_cfg(ONE_FUNCTION);
        assert!(only_function(&cfg).set_exits(HashSet::new()));
        FunctionAssertionPass::run(&cfg);
    }
}
