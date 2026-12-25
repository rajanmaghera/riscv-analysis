use std::rc::Rc;

use crate::cfg::{CfgNode, Segment};
use crate::{
    cfg::Cfg,
    parser::InstructionProperties,
    passes::{CfgError, EdgesBuilt, GenerationPass},
};

/// Calculate the next and previous nodes for each node in the CFG.
///
/// This allows for easier (and required) traversal of the CFG.
/// This must be run before most passes.
pub struct NodeDirectionPass;
impl GenerationPass for NodeDirectionPass {
    type Input = Cfg;
    type Output = EdgesBuilt;

    fn run(mut cfg: Cfg) -> Result<EdgesBuilt, Box<CfgError>> {
        let mut fallthrough_from: Option<Rc<CfgNode>> = None;
        let mut edges_to_insert = Vec::new();
        let mut provisional_edges_to_insert = Vec::new();
        for node in cfg.iter_source() {
            if node.segment() != Segment::Text {
                continue;
            }
            if let Some(label) = node.jumps_to() {
                if let Some(jump_to_node) = cfg.iter_source().find(|n| n.labels().contains(&label))
                {
                    edges_to_insert.push((Rc::clone(node), Rc::clone(jump_to_node)));
                }
            }

            if let Some(p) = fallthrough_from {
                if p.might_terminate() {
                    provisional_edges_to_insert.push((Rc::clone(&p), Rc::clone(node)));
                } else {
                    edges_to_insert.push((Rc::clone(&p), Rc::clone(node)));
                }
            }

            fallthrough_from = node.falls_through().then(|| Rc::clone(node));
        }
        for (from, to) in edges_to_insert {
            cfg.insert_edge(&from, &to);
        }
        for (from, to) in provisional_edges_to_insert {
            cfg.insert_provisional_edge(&from, &to);
        }

        Ok(EdgesBuilt(cfg))
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::parser::ProgramEntryType;
    use crate::{parser::RVStringParser, passes::GenerationPass};

    fn run_pass(text: &str) -> Cfg {
        let parser_output = RVStringParser::parse_from_text(text);
        assert_eq!(parser_output.errors.len(), 0);
        let cfg = Cfg::new(
            parser_output,
            None,
            &None,
            &ProgramEntryType::FirstInstruction,
        )
        .unwrap();
        NodeDirectionPass::run(cfg).unwrap().0
    }

    #[test]
    fn test_immediate_exit() {
        let input = "\
            main:       \n\
            li a7, 10   \n\
            ecall       \n";
        let cfg = run_pass(input);
        let nodes = cfg.nodes();
        assert_eq!(nodes.len(), 2);
        assert_eq!(nodes[0].labels().len(), 1);
        assert_eq!(
            nodes[0].labels().iter().next().unwrap().get().as_str(),
            "main"
        );
        assert_eq!(cfg.get_prevs(nodes[0].as_ref()).len(), 0);
        assert_eq!(cfg.get_nexts(nodes[0].as_ref()).len(), 1);
        assert_eq!(cfg.get_prevs(nodes[1].as_ref()).len(), 1);
        assert_eq!(cfg.get_nexts(nodes[1].as_ref()).len(), 0);
    }
}
