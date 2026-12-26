pub mod error;
pub mod formats;
pub mod paths;

pub use error::{Error, Result};
pub mod git;
pub mod index;
pub mod platform;
pub mod store;
pub mod tracker;

pub use store::Store;
pub mod adapters;
pub mod analysis;
pub mod diagnostics;
pub mod env;
pub mod identity;
pub mod matcher;
pub mod repair;
pub mod settings;
