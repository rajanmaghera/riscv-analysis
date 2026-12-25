use crate::cfg::Cfg;

/// A [`Cfg`] whose nodes are connected by edges.
///
/// The types in this module record how far the analysis of a [`Cfg`] has got. Each
/// [`GenerationPass`](super::GenerationPass) consumes the stage it needs and returns the
/// next one, so running the passes out of order does not compile:
///
/// ```
/// use riscv_analysis::analysis::AvailableValuePass;
/// use riscv_analysis::gen::FunctionMarkupPass;
/// use riscv_analysis::passes::{CfgError, EdgesBuilt, GenerationPass, ValuesAnalysed};
///
/// fn analyse(cfg: EdgesBuilt) -> Result<ValuesAnalysed, Box<CfgError>> {
///     AvailableValuePass::run(FunctionMarkupPass::run(cfg)?)
/// }
/// ```
///
/// ```compile_fail,E0308
/// use riscv_analysis::analysis::AvailableValuePass;
/// use riscv_analysis::passes::{CfgError, EdgesBuilt, GenerationPass, ValuesAnalysed};
///
/// fn analyse(cfg: EdgesBuilt) -> Result<ValuesAnalysed, Box<CfgError>> {
///     AvailableValuePass::run(cfg)
/// }
/// ```
pub struct EdgesBuilt(pub(crate) Cfg);

/// A [`Cfg`] whose functions and call sites have been found.
pub struct FunctionsMarked(pub(crate) Cfg);

/// A [`Cfg`] whose nodes have available values, and whose functions have their final exits.
pub struct ValuesAnalysed(pub(crate) Cfg);
