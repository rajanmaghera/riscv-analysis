use super::CfgSourceIterator;
use super::Function;
use super::{CfgBreadthFirstIterator, ExternalFunction};
use super::{CfgNode, RegisterSet};
use crate::analysis::HasGenKillInfo;
use crate::parser;
use crate::parser::RVInstructionNode;
use crate::parser::{HasIdentity, HasRegisterSets, InstructionProperties};
use crate::parser::{LabelStringToken, ProgramEntryType, RVParserOutput};
use crate::parser::{RVRegister, RegisterToken};
use crate::passes::CfgError;
use itertools::Itertools;
use std::collections::HashSet;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use uuid::Uuid;

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Cfg {
    nodes: Vec<Rc<CfgNode>>,
    nexts: HashMap<Uuid, HashSet<Rc<CfgNode>>>,
    prevs: HashMap<Uuid, HashSet<Rc<CfgNode>>>,
    provisional_nexts: HashMap<Uuid, HashSet<Rc<CfgNode>>>,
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

        let nexts = nodes.iter().map(|x| (x.id(), HashSet::new())).collect();
        let prevs = nodes.iter().map(|x| (x.id(), HashSet::new())).collect();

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
            nexts,
            prevs,
            provisional_nexts: HashMap::new(),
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
            visited.insert(node.id());
            queue.extend(self.get_nexts(node));
        }

        while let Some(next) = queue.pop_front() {
            if !visited.insert(next.id()) {
                continue;
            }
            if let Some(read) = next.reads_from().into_iter().find(|read| *read == item) {
                first_reads.insert(next.id(), read);
            } else if !Self::overwrites(next, item) {
                queue.extend(self.get_nexts(next));
            }
        }

        self.nodes
            .iter()
            .filter_map(|reader| {
                let read = first_reads.remove(&reader.id())?;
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

    /// Get the successors of a given node.
    ///
    /// # Panics
    ///
    /// Panics if the node does not exist on this CFG.
    pub fn get_nexts<'a>(
        &'a self,
        node: &'a CfgNode,
    ) -> impl ExactSizeIterator<Item = &'a Rc<CfgNode>> + 'a {
        self.nexts.get(&node.id()).unwrap().iter()
    }

    /// Get the predecessors of a given node.
    ///
    /// # Panics
    ///
    /// Panics if the node does not exist on this CFG.
    pub fn get_prevs<'a>(
        &'a self,
        node: &'a CfgNode,
    ) -> impl ExactSizeIterator<Item = &'a Rc<CfgNode>> + 'a {
        self.prevs.get(&node.id()).unwrap().iter()
    }

    /// Insert an edge from one node to another.
    ///
    /// # Panics
    ///
    /// Panics if the nodes `from` and `to` do not exist on this CFG.
    pub fn insert_edge(&mut self, from: &Rc<CfgNode>, to: &Rc<CfgNode>) {
        self.nexts
            .get_mut(&from.id())
            .unwrap()
            .insert(Rc::clone(to));
        self.prevs
            .get_mut(&to.id())
            .unwrap()
            .insert(Rc::clone(from));
    }

    /// Insert a provisional edge from one node to another.
    ///
    /// These edges are not inserted initially, but later can be promoted to
    /// a real edge
    pub fn insert_provisional_edge(&mut self, from: &Rc<CfgNode>, to: &Rc<CfgNode>) {
        let entry = self.provisional_nexts.entry(from.id()).or_default();
        entry.insert(Rc::clone(to));
    }

    /// Promote a provisional edge to a real edge, if they exist.
    ///
    /// This function returns if a modification was made
    #[must_use]
    pub fn promote_provisional_nexts_to_real(&mut self, from: &Rc<CfgNode>) -> bool {
        if let Some(tos) = self.provisional_nexts.remove(&from.id()) {
            for to in tos {
                self.insert_edge(from, &to);
            }
            true
        } else {
            false
        }
    }

    /// Remove an edge from one node to another.
    ///
    /// # Panics
    ///
    /// Panics if the nodes `from` and `to` do not exist on this CFG.
    pub fn remove_edge(&mut self, from: &CfgNode, to: &CfgNode) -> bool {
        let res_1 = self.nexts.get_mut(&from.id()).unwrap().remove(to);
        let res_2 = self.prevs.get_mut(&to.id()).unwrap().remove(from);
        res_1 | res_2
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
    use crate::parser::{ProgramEntryType, RVRegister, RVStringParser};
    use crate::passes::{DiagnosticLocation, Manager};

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
}
