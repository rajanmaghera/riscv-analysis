use super::CfgSourceIterator;
use super::Function;
use super::{CfgBreadthFirstIterator, ExternalFunction};
use super::{CfgNode, RegisterSet};
use crate::analysis::HasGenKillInfo;
use crate::parser;
use crate::parser::RVInstructionNode;
use crate::parser::{HasRegisterSets, InstructionProperties};
use crate::parser::{LabelStringToken, ProgramEntryType, RVParserOutput};
use crate::parser::{RVRegister, RegisterToken};
use crate::passes::CfgError;
use itertools::Itertools;
use std::collections::HashSet;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::rc::Rc;

/// The position of a node in the source order of its `Cfg`.
///
/// Only `Cfg::new` creates these, one for each node that it registers.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Clone, Copy)]
pub struct NodeId(usize);

/// The edges of one node. Each set is in source order.
#[derive(Debug, Default, PartialEq, Eq, Clone)]
struct NodeEdges {
    nexts: BTreeMap<NodeId, Rc<CfgNode>>,
    prevs: BTreeMap<NodeId, Rc<CfgNode>>,
    provisional_nexts: BTreeMap<NodeId, Rc<CfgNode>>,
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Cfg {
    nodes: Vec<Rc<CfgNode>>,
    /// The edges of each node in `nodes`, at the same position.
    edges: Vec<NodeEdges>,
    pub label_node_map: HashMap<String, Rc<CfgNode>>,
    functions: HashSet<Rc<Function>>,
    label_function_map: HashMap<LabelStringToken, Rc<Function>>,
    label_external_function_map: HashMap<LabelStringToken, ExternalFunction>,
    function_to_call_sites_map: HashMap<Rc<Function>, HashSet<Rc<CfgNode>>>,
}

impl Cfg {
    /// Get an iterator over the `Cfg` nodes in source order.
    #[must_use]
    pub fn iter_source(&self) -> CfgSourceIterator<'_> {
        CfgSourceIterator::new(self)
    }

    /// Get an iterator over the `Cfg` nodes that are reachable using the
    /// nexts of `node`.
    #[must_use]
    pub fn iter_breadth_first<'a>(&'a self, node: &'a Rc<CfgNode>) -> CfgBreadthFirstIterator<'a> {
        CfgBreadthFirstIterator::new(self, node)
    }

    /// Get a function by its name
    #[must_use]
    pub fn get_function(&self, name: &LabelStringToken) -> Option<&Rc<Function>> {
        self.label_function_map.get(name)
    }

    /// Get every function in the program
    pub fn get_all_functions(&self) -> impl Iterator<Item = &Rc<Function>> {
        self.functions.iter()
    }

    /// Insert a new function
    pub fn insert_function(&mut self, label: LabelStringToken, func: Rc<Function>) {
        self.functions.insert(Rc::clone(&func));
        self.function_to_call_sites_map
            .insert(Rc::clone(&func), HashSet::new());
        self.label_function_map.insert(label, func);
    }

    /// Remove every function and every node's function annotations, so that
    /// functions can be marked again from scratch.
    pub fn clear_functions(&mut self) {
        for node in &self.nodes {
            node.clear_functions();
        }
        self.functions.clear();
        self.label_function_map.clear();
        self.function_to_call_sites_map.clear();
    }

    /// Get the arguments stated for a function in the program, if it was
    /// given a signature.
    #[must_use]
    pub fn stated_arguments(&self, function: &Function) -> Option<RegisterSet> {
        function
            .labels()
            .iter()
            .filter_map(|label| self.get_external_function(label))
            .map(ExternalFunction::arguments)
            .reduce(|acc, x| acc | x)
    }

    /// Get the external functions of the CFG.
    #[must_use]
    pub fn get_external_function(&self, name: &LabelStringToken) -> Option<&ExternalFunction> {
        self.label_external_function_map.get(name)
    }

    /// Get the nodes of the CFG
    #[must_use]
    pub fn nodes(&self) -> &Vec<Rc<CfgNode>> {
        &self.nodes
    }
}

trait BaseCfgGen {
    fn call_names(&self) -> HashSet<LabelStringToken>;
    fn jump_names(&self) -> HashSet<LabelStringToken>;
    fn load_names(&self) -> HashSet<LabelStringToken>;
}

impl BaseCfgGen for Vec<RVInstructionNode> {
    fn call_names(&self) -> HashSet<LabelStringToken> {
        self.iter()
            .filter_map(parser::RVInstructionNode::calls_to)
            .collect()
    }

    fn jump_names(&self) -> HashSet<LabelStringToken> {
        self.iter()
            .filter_map(parser::RVInstructionNode::jumps_to)
            .collect()
    }

    fn load_names(&self) -> HashSet<LabelStringToken> {
        self.iter()
            .filter_map(parser::RVInstructionNode::reads_address_of)
            .collect()
    }
}
impl Cfg {
    pub fn new(
        parser_output: RVParserOutput,
        predefined_call_names: Option<&HashSet<LabelStringToken>>,
        external_functions: &Option<HashSet<(LabelStringToken, RegisterSet, RegisterSet)>>,
        program_entry: &ProgramEntryType,
    ) -> Result<Cfg, Box<CfgError>> {
        let program_entry = parser_output.resolve_program_entry(program_entry);
        let mut labels = HashMap::new();
        let mut nodes = Vec::new();

        let mut defined_labels = parser_output.all_defined_labels;
        if let Some(new_set) = &external_functions {
            defined_labels.extend(new_set.iter().map(|(name, _, _)| name.clone()));
        }
        let call_names = {
            let mut set = parser_output.nodes.call_names();
            if let Some(new_set) = predefined_call_names {
                set.extend(new_set.clone());
            }
            set
        };
        let jump_names = parser_output.nodes.jump_names();
        let load_names = parser_output.nodes.load_names();

        let all_label_targets: HashSet<_> = call_names
            .iter()
            .chain(jump_names.iter())
            .chain(load_names.iter())
            .cloned()
            .collect();
        let undefined_labels: HashSet<_> = all_label_targets
            .difference(&defined_labels)
            .cloned()
            .collect();

        if !undefined_labels.is_empty() {
            return Err(Box::new(CfgError::LabelsNotDefined(undefined_labels)));
        }

        if let ProgramEntryType::LookForLabel(name) = &program_entry {
            if !defined_labels.contains(name) {
                return Err(Box::new(CfgError::LabelsNotDefined(HashSet::from([
                    name.clone()
                ]))));
            }
        }

        for (idx, node) in parser_output.nodes.into_iter().enumerate() {
            let is_program_entry = match &program_entry {
                ProgramEntryType::LookForLabel(l) => node.label_names().contains(&l),
                ProgramEntryType::FirstInstruction => idx == 0,
                ProgramEntryType::None => false,
            };

            for label in node.label_names() {
                if labels.keys().any(|x| x == label.as_str()) {
                    return Err(Box::new(CfgError::DuplicateLabel(label.clone())));
                }
            }

            let is_function_entry = node.label_names().any(|label| call_names.contains(label));
            let is_address_taken = node.label_names().any(|label| load_names.contains(label));

            let current_labels = node.label_names().cloned().collect::<HashSet<_>>();

            let new_node = Rc::new(CfgNode::new(
                NodeId(idx),
                node,
                is_function_entry,
                is_program_entry,
                is_address_taken,
            ));

            for label in current_labels {
                labels.insert(label.to_string(), Rc::clone(&new_node));
            }

            nodes.push(new_node);
        }

        let edges = vec![NodeEdges::default(); nodes.len()];

        let label_external_function_map: HashMap<_, _> = external_functions
            .iter()
            .flat_map(|x| x.iter())
            .map(|(name, args, rets)| {
                (
                    name.clone(),
                    ExternalFunction::new([name.clone()].into_iter().collect(), *args, *rets),
                )
            })
            .collect();

        Ok(Cfg {
            nodes,
            edges,
            label_function_map: HashMap::new(),
            functions: HashSet::new(),
            label_node_map: labels,
            label_external_function_map,
            function_to_call_sites_map: HashMap::new(),
        })
    }

    /// Perform a backwards search to find the first node that stores to the given register.
    ///
    /// From a given end point, like a return value, find the first node that stores to the given register.
    /// This function works by traversing the previous nodes until it finds a node that stores to the given register.
    /// This is used to correctly mark up the first store to a register that might
    /// have been incorrect.
    ///
    /// Find the first reads of `item` after `node`, searching forward from
    /// the successors of `node`. `node` itself is not searched: use this
    /// after a call, whose own reads happen before the clobber.
    pub fn error_ranges_for_first_usage(
        &self,
        node: &Rc<CfgNode>,
        item: RVRegister,
    ) -> Vec<RegisterToken> {
        self.first_usage_ranges(node, item, false)
            .into_iter()
            .map(|(_, reg)| reg)
            .collect()
    }

    /// Find the first reads of `item` starting at `node` itself. Use this
    /// at a function or program entry, where the entry instruction can be
    /// the first read.
    pub fn error_ranges_for_first_usage_from(
        &self,
        node: &Rc<CfgNode>,
        item: RVRegister,
    ) -> Vec<RegisterToken> {
        self.first_usage_ranges(node, item, true)
            .into_iter()
            .map(|(_, reg)| reg)
            .collect()
    }

    /// Like `error_ranges_for_first_usage_from`, but also return the node
    /// that makes each read.
    pub fn first_usages_from(
        &self,
        node: &Rc<CfgNode>,
        item: RVRegister,
    ) -> Vec<(Rc<CfgNode>, RegisterToken)> {
        self.first_usage_ranges(node, item, true)
    }

    fn first_usage_ranges(
        &self,
        node: &Rc<CfgNode>,
        item: RVRegister,
        include_start: bool,
    ) -> Vec<(Rc<CfgNode>, RegisterToken)> {
        let mut queue = VecDeque::new();
        let mut visited = HashSet::new();
        let mut first_reads = HashMap::new();

        if include_start {
            queue.push_back(node);
        } else {
            visited.insert(node.node_id());
            queue.extend(self.get_nexts(node));
        }

        while let Some(next) = queue.pop_front() {
            if !visited.insert(next.node_id()) {
                continue;
            }
            if let Some(read) = next.reads_from().into_iter().find(|read| *read == item) {
                first_reads.insert(next.node_id(), read);
            } else if !Self::overwrites(next, item) {
                queue.extend(self.get_nexts(next));
            }
        }

        self.nodes
            .iter()
            .filter_map(|reader| {
                let read = first_reads.remove(&reader.node_id())?;
                Some((Rc::clone(reader), read))
            })
            .collect()
    }

    /// Whether `item` no longer holds its old value after `node`. Like the
    /// liveness analysis, this takes calls and ecalls to overwrite every
    /// caller-saved register.
    fn overwrites(node: &CfgNode, item: RVRegister) -> bool {
        node.kill_reg().contains(&item)
            || ((node.is_call() || node.is_ecall())
                && RVRegister::caller_saved_set().contains(&item))
    }

    /// Get the position of a node in `nodes` and `edges`.
    ///
    /// Every node is created with its position by `Cfg::new`, so this only
    /// fails for a node that was taken from a different CFG.
    fn position(&self, node: &CfgNode) -> usize {
        let NodeId(position) = node.node_id();
        assert!(
            self.nodes
                .get(position)
                .is_some_and(|own| std::ptr::eq(own.as_ref(), node)),
            "the node belongs to a different CFG"
        );
        position
    }

    fn edges(&self, node: &CfgNode) -> &NodeEdges {
        self.edges.get(self.position(node)).unwrap()
    }

    fn edges_mut(&mut self, node: &CfgNode) -> &mut NodeEdges {
        let position = self.position(node);
        self.edges.get_mut(position).unwrap()
    }

    /// Get the successors of a given node, in source order.
    ///
    /// # Panics
    ///
    /// Panics if the node belongs to a different CFG.
    pub fn get_nexts<'a>(
        &'a self,
        node: &'a CfgNode,
    ) -> impl ExactSizeIterator<Item = &'a Rc<CfgNode>> + 'a {
        self.edges(node).nexts.values()
    }

    /// Get the predecessors of a given node, in source order.
    ///
    /// # Panics
    ///
    /// Panics if the node belongs to a different CFG.
    pub fn get_prevs<'a>(
        &'a self,
        node: &'a CfgNode,
    ) -> impl ExactSizeIterator<Item = &'a Rc<CfgNode>> + 'a {
        self.edges(node).prevs.values()
    }

    /// Insert an edge from one node to another.
    ///
    /// # Panics
    ///
    /// Panics if `from` or `to` belongs to a different CFG.
    pub fn insert_edge(&mut self, from: &Rc<CfgNode>, to: &Rc<CfgNode>) {
        self.edges_mut(from)
            .nexts
            .insert(to.node_id(), Rc::clone(to));
        self.edges_mut(to)
            .prevs
            .insert(from.node_id(), Rc::clone(from));
    }

    /// Insert a provisional edge from one node to another.
    ///
    /// These edges are not inserted initially, but later can be promoted to
    /// a real edge
    ///
    /// # Panics
    ///
    /// Panics if `from` belongs to a different CFG.
    pub fn insert_provisional_edge(&mut self, from: &Rc<CfgNode>, to: &Rc<CfgNode>) {
        self.edges_mut(from)
            .provisional_nexts
            .insert(to.node_id(), Rc::clone(to));
    }

    /// Promote a provisional edge to a real edge, if they exist.
    ///
    /// This function returns if a modification was made
    ///
    /// # Panics
    ///
    /// Panics if `from` belongs to a different CFG.
    #[must_use]
    pub fn promote_provisional_nexts_to_real(&mut self, from: &Rc<CfgNode>) -> bool {
        let tos = std::mem::take(&mut self.edges_mut(from).provisional_nexts);
        for to in tos.values() {
            self.insert_edge(from, to);
        }
        !tos.is_empty()
    }

    /// Remove an edge from one node to another.
    ///
    /// # Panics
    ///
    /// Panics if `from` or `to` belongs to a different CFG.
    pub fn remove_edge(&mut self, from: &CfgNode, to: &CfgNode) -> bool {
        let res_1 = self.edges_mut(from).nexts.remove(&to.node_id());
        let res_2 = self.edges_mut(to).prevs.remove(&from.node_id());
        res_1.is_some() | res_2.is_some()
    }

    /// Get the nodes that call this function
    ///
    /// # Panics
    ///
    /// Panics if the function does not exist on this CFG.
    pub fn get_call_sites(&self, function: &Rc<Function>) -> impl Iterator<Item = &Rc<CfgNode>> {
        self.function_to_call_sites_map
            .get(function)
            .unwrap()
            .iter()
    }

    /// Insert a call site for a function.
    ///
    /// # Panics
    ///
    /// Panics if the function does not exist on this cfg
    pub fn insert_call_site(&mut self, function: &Rc<Function>, node: Rc<CfgNode>) {
        self.function_to_call_sites_map
            .get_mut(function)
            .unwrap()
            .insert(node);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gen::NodeDirectionPass;
    use crate::parser::RVStringParser;
    use crate::passes::{DiagnosticLocation, GenerationPass, Manager};

    /// The lines of the first reads of t0, searching from the first line.
    fn first_read_lines(input: &str, include_start: bool) -> Vec<usize> {
        let parser_output = RVStringParser::parse_from_text(input);
        assert_eq!(parser_output.errors.len(), 0);
        let cfg = Manager::gen_full_cfg(&parser_output, None, &ProgramEntryType::FirstInstruction)
            .unwrap();
        let start = cfg.iter_source().next().unwrap();
        cfg.first_usage_ranges(start, RVRegister::X5, include_start)
            .iter()
            .map(|(_, reg)| reg.range().start().zero_idx_line())
            .collect()
    }

    #[test]
    fn first_usage_reports_a_read_on_each_path() {
        let input = "beq a0, zero, far\n\
                     addi a1, t0, 1\n\
                     addi a2, t0, 1\n\
                     j end\n\
                     far: nop\n\
                     addi a3, t0, 1\n\
                     end: li a7, 10\n\
                     ecall\n";
        assert_eq!(first_read_lines(input, true), [1, 5]);
        assert_eq!(first_read_lines(input, false), [1, 5]);
    }

    #[test]
    fn first_usage_stops_only_the_path_that_writes() {
        let input = "beq a0, zero, far\n\
                     li t0, 1\n\
                     addi a1, t0, 1\n\
                     j end\n\
                     far: nop\n\
                     nop\n\
                     addi a3, t0, 1\n\
                     end: li a7, 10\n\
                     ecall\n";
        assert_eq!(first_read_lines(input, true), [6]);
    }

    #[test]
    fn first_usage_stops_at_a_call_that_clobbers_the_register() {
        let input = "beq a0, zero, far\n\
                     jal f\n\
                     addi a1, t0, 1\n\
                     j end\n\
                     far: nop\n\
                     nop\n\
                     addi a3, t0, 1\n\
                     end: li a7, 10\n\
                     ecall\n\
                     f: ret\n";
        assert_eq!(first_read_lines(input, true), [6]);
    }

    #[test]
    fn first_usage_counts_a_node_that_reads_and_writes_as_a_read() {
        let input = "addi t0, t0, 1\n\
                     addi t0, t0, 1\n\
                     addi a1, t0, 1\n\
                     li a7, 10\n\
                     ecall\n";
        assert_eq!(first_read_lines(input, true), [0]);
        assert_eq!(first_read_lines(input, false), [1]);
    }

    #[test]
    fn first_usage_from_a_write_finds_nothing() {
        let input = "li t0, 1\n\
                     addi a1, t0, 1\n\
                     li a7, 10\n\
                     ecall\n";
        assert_eq!(first_read_lines(input, true), []);
        assert_eq!(first_read_lines(input, false), [1]);
    }

    fn gen_cfg(input: &str) -> Cfg {
        let parser_output = RVStringParser::parse_from_text(input);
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

    fn ids<'a>(nodes: impl Iterator<Item = &'a Rc<CfgNode>>) -> Vec<usize> {
        nodes.map(|node| node.node_id().0).collect()
    }

    const BRANCHES: &str = "beq a0, zero, end\n\
                            beq a1, zero, end\n\
                            beq a2, zero, end\n\
                            addi a3, a3, 1\n\
                            end: beq a4, zero, end\n\
                            li a7, 10\n\
                            ecall\n";

    #[test]
    fn edges_are_in_source_order() {
        let cfg = gen_cfg(BRANCHES);
        assert_eq!(ids(cfg.iter_source()), [0, 1, 2, 3, 4, 5, 6]);
        assert_eq!(ids(cfg.get_nexts(&cfg.nodes()[0])), [1, 4]);
        assert_eq!(ids(cfg.get_nexts(&cfg.nodes()[4])), [4, 5]);
        assert_eq!(ids(cfg.get_prevs(&cfg.nodes()[4])), [0, 1, 2, 3, 4]);
        assert_eq!(
            ids(cfg.iter_breadth_first(&cfg.nodes()[0])),
            [0, 1, 4, 2, 5, 3, 6]
        );
    }

    #[test]
    fn provisional_edges_are_promoted_once() {
        let mut cfg = gen_cfg("ecall\naddi a0, a0, 1\n");
        let from = Rc::clone(&cfg.nodes()[0]);
        assert_eq!(cfg.get_nexts(&from).len(), 0);
        assert!(cfg.promote_provisional_nexts_to_real(&from));
        assert_eq!(ids(cfg.get_nexts(&from)), [1]);
        assert_eq!(ids(cfg.get_prevs(&cfg.nodes()[1])), [0]);
        assert!(!cfg.promote_provisional_nexts_to_real(&from));
    }

    #[test]
    #[should_panic(expected = "the node belongs to a different CFG")]
    fn node_of_another_cfg_is_rejected() {
        let cfg = gen_cfg(BRANCHES);
        let other = gen_cfg(BRANCHES);
        let _ = cfg.get_nexts(&other.nodes()[0]).len();
    }
}
