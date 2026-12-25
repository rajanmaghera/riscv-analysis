use std::collections::BTreeMap;
use std::ops::Bound;
use std::rc::Rc;

use crate::cfg::{Cfg, CfgNode, NodeId};

/// The nodes that still have to be analysed, visited in repeated sweeps over
/// the program in source order.
pub(super) struct Worklist {
    pending: BTreeMap<NodeId, Rc<CfgNode>>,
    last: Bound<NodeId>,
}

impl Worklist {
    /// A worklist that contains every node of `cfg`.
    pub(super) fn new(cfg: &Cfg) -> Self {
        let mut worklist = Self {
            pending: BTreeMap::new(),
            last: Bound::Unbounded,
        };
        worklist.extend(cfg.nodes());
        worklist
    }

    pub(super) fn extend<'a>(&mut self, nodes: impl IntoIterator<Item = &'a Rc<CfgNode>>) {
        self.pending.extend(
            nodes
                .into_iter()
                .map(|node| (node.node_id(), Rc::clone(node))),
        );
    }

    pub(super) fn pop(&mut self) -> Option<Rc<CfgNode>> {
        let id = *self
            .pending
            .range((self.last, Bound::Unbounded))
            .next()
            .or_else(|| self.pending.first_key_value())?
            .0;
        self.last = Bound::Excluded(id);
        self.pending.remove(&id)
    }
}
