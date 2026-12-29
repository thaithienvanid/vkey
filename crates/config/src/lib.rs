//! Settings: what they are, how they are stored, and which of them an administrator fixes.

mod apps;
mod ipc;
mod schema;
#[cfg(feature = "fs")]
pub mod store;
#[cfg(all(test, feature = "fs"))]
mod tests;

pub use apps::*;
pub use ipc::*;
pub use schema::*;

pub const BUNDLE_ID_APP: &str = "dev.vkey.app";
pub const BUNDLE_ID_IME: &str = "dev.vkey.inputmethod.vkey";
