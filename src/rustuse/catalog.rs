//! RustUse crate and primitive catalog.
//!
//! Search and lookup use generated static data so catalog commands work
//! anywhere. The local discovery, generation and check commands inspect
//! package names on disk without changing the bundled index.

pub(crate) mod generated;
pub(crate) mod index;
pub(crate) mod local;
pub(crate) mod lookup;
pub(crate) mod model;
pub(crate) mod search;

pub(crate) use lookup::{all_entries, find_by_name};
pub(crate) use search::search;
