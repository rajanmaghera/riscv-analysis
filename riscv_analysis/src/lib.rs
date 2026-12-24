#![deny(clippy::all, clippy::pedantic, clippy::cargo)]
#![deny(
    clippy::try_err,
    clippy::string_to_string,
    clippy::string_slice,
    clippy::shadow_unrelated,
    clippy::unseparated_literal_suffix,
    clippy::as_underscore,
    clippy::clone_on_ref_ptr,
    clippy::dbg_macro,
    clippy::decimal_literal_representation,
    clippy::deref_by_slicing,
    clippy::empty_drop,
    clippy::empty_structs_with_brackets,
    clippy::exit,
    clippy::expect_used,
    clippy::let_underscore_must_use
)]
#![deny(
    clippy::panic_in_result_fn,
    clippy::use_debug,
    clippy::todo,
    clippy::indexing_slicing
)]
#![allow(clippy::multiple_crate_versions)]
#![allow(clippy::module_name_repetitions)]
#![allow(clippy::mutable_key_type)]
#![allow(clippy::missing_errors_doc)]

pub mod analysis;
pub mod cfg;
pub mod fix;
pub mod gen;
pub mod lints;
pub mod parser;
pub mod passes;
pub mod reader;
