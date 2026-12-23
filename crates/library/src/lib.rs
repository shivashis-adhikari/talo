//! Everything TALO keeps about your files besides the files themselves. The app window and the
//! assistant tools both work through this, so an edit is saved, recorded and undone the same way
//! whoever makes it.

pub mod changes;
pub mod commands;
mod comments;
mod db;
mod disk;
mod error;
pub mod examples;
pub mod export;
pub mod files;
pub mod links;
pub mod record;
pub mod store;
pub mod templates;
#[cfg(test)]
mod tests;
pub mod tools;

pub use error::{Fail, Result};
pub use store::{Library, Live};
