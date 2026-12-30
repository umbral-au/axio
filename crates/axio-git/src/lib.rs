//! Reads what changed in a repository: files on disk, the index, branches and
//! history. It compares texts line by line, stays within a time and a size and
//! leaves out what may hold a credential. Only [`run`] and [`changes::write`]
//! start Git.
//!
//! Two modules change a repository, [`changes::stage`] and [`changes::commit`].
//! Their `prepare` only reads and returns a plan. Their `apply` takes a plan
//! that a person has confirmed, checks all of it again and only then writes. Git
//! uses the person's settings and programs only as far as a caller hands them in.
//!
//! What never goes in: a question to a person or their answer, what a person
//! allows, where Axio keeps its own data, a model, and anything about a window
//! or a terminal. The engine reads Git for a model in its own way, and starts
//! it only in a project that a person trusts.

pub mod changes;
pub mod lines;
pub mod run;
