//! Finds a phrase across the files of a project.
use super::*;
use picker::{Entry, Picker, files};
use std::sync::Arc;
mod list;
mod results;
mod scan;
pub use results::Results;
pub use scan::{Hit, Location};
pub(crate) use scan::{Scan, newline, valid_query};
