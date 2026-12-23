use crate::cfg::{Cfg, CfgNode};
use std::{
    collections::{HashSet, VecDeque},
    rc::Rc,
};

/// Iterate over all nodes in the order that they appear in the source file.
///
/// If there are multiple files, nodes in the same file will be grouped by
/// the order they are included.
pub struct CfgSourceIterator<'a> {
    nodes: std::slice::Iter<'a, Rc<CfgNode>>,
}

impl<'a> CfgSourceIterator<'a> {
    /// Create a new source order iterator
    #[must_use]
    pub fn new(cfg: &'a Cfg) -> Self {
        Self {
            nodes: cfg.nodes().iter(),
        }
    }
}

impl<'a> Iterator for CfgSourceIterator<'a> {
    type Item = &'a Rc<CfgNode>;

    fn next(&mut self) -> Option<Self::Item> {
        self.nodes.next()
    }
}

impl DoubleEndedIterator for CfgSourceIterator<'_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        self.nodes.next_back()
    }
}

/// Iterate over all CFG nodes reachable from some start node, using the nexts.
///
/// This iterator uses the `nexts()` functions of each CFG node. Thus if the
/// `NodeDirectionPass` has not run yet, only the start node will be iterated
/// over.
///
/// You must not modify the key of any CFG node during the traversal.
pub struct CfgBreadthFirstIterator<'a> {
    cfg: &'a Cfg,
    queue: VecDeque<&'a Rc<CfgNode>>,
    visited: HashSet<&'a Rc<CfgNode>>,
}

impl<'a> CfgBreadthFirstIterator<'a> {
    /// Create a new iterator over all nodes reachable from `start`.
    #[must_use]
    pub fn new(cfg: &'a Cfg, start: &'a Rc<CfgNode>) -> Self {
        Self {
            cfg,
            queue: VecDeque::from([start]),
            visited: HashSet::new(),
        }
    }
}

impl<'a> Iterator for CfgBreadthFirstIterator<'a> {
    type Item = &'a Rc<CfgNode>;

    fn next(&mut self) -> Option<Self::Item> {
        while let Some(node) = self.queue.pop_front() {
            // Skip over nodes we have already visited
            if self.visited.contains(node) {
                continue;
            }

            // Mark this node as visited
            self.visited.insert(node);

            // Add all successor nodes to the queue
            for suc in self.cfg.get_nexts(node) {
                self.queue.push_back(suc);
            }

            return Some(node);
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use crate::cfg::{Cfg, CfgNode};
    use crate::gen::NodeDirectionPass;
    use crate::parser::{ProgramEntryType, RVStringParser};
    use crate::passes::{DiagnosticLocation, GenerationPass};

    /// Generate the complete CFG from an input string.
    fn gen_cfg(input: &str) -> Cfg {
        let parser_output = RVStringParser::parse_from_text(input);
        assert_eq!(parser_output.errors.len(), 0);
        Cfg::new(
            parser_output,
            None,
            &None,
            &ProgramEntryType::FirstInstruction,
        )
        .unwrap()
    }

    #[test]
    fn empty() {
        let input = "";
        let cfg = gen_cfg(input);
        let mut iterator = cfg.iter_source();

        iterator.next(); // There is a program entry node by default
        assert_eq!(iterator.next(), None);
    }

    #[test]
    fn breadth_first_visits_nodes_in_order_of_distance() {
        let input = "beq a0, zero, far\n\
                     addi a1, a1, 1\n\
                     addi a1, a1, 1\n\
                     far: addi a2, a2, 1\n\
                     li a7, 10\n\
                     ecall\n";
        let distance_by_line = [0, 1, 2, 1, 2, 3];
        let mut cfg = gen_cfg(input);
        NodeDirectionPass::run(&mut cfg).unwrap();
        let line = |node: &CfgNode| node.node().range().start().zero_idx_line();
        let start = cfg.iter_source().next().unwrap();

        let distances: Vec<usize> = cfg
            .iter_breadth_first(start)
            .map(|node| distance_by_line[line(node)])
            .collect();
        assert_eq!(distances.len(), distance_by_line.len());
        assert!(distances.is_sorted(), "{distances:?}");
    }
}
