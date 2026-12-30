//! Reads what changed in a repository: files on disk, the index, branches and
//! history. It compares texts line by line, stays within a time and a size,
//! leaves out what may hold a credential, and changes nothing. Only [`run`]
//! starts Git.
//!
//! What never goes in: a question to a person or their answer, what a person
//! allows, where Axio keeps its own data, a model, and anything about a window
//! or a terminal. The engine reads Git for a model in its own way, and starts
//! it only in a project that a person trusts.

pub mod changes;
pub mod lines;
pub mod run;
