//! Shared, offline runtime contract. No extraction, network or calculator dependencies.
pub mod locale;
pub mod pack;
pub mod pack_domains;
pub mod skills;

pub use locale::{LOCALE_SCHEMA_VERSION, LocaleMeta, LocalePack};
pub use pack::*;
