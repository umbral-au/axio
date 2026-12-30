//! Values and text rules shared across processes. Each caller owns its
//! decisions, file access and handling of unknown or malformed input.

pub mod answer;
pub mod folder;
pub mod model;
pub mod picture;
pub mod provider;
pub mod review_text;
pub mod token;

#[cfg(test)]
mod tests;
