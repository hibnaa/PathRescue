pub mod error;
pub mod formats;
pub mod paths;

pub use error::{Error, Result};
pub mod platform;
pub mod git;
pub mod index;
pub mod store;
pub mod tracker;

pub use store::Store;
pub mod identity;
pub mod matcher;
