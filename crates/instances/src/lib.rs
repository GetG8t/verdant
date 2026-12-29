//! Instance lifecycle: storage, loader installation, Minecraft launching,
//! pack installation and content management.

pub mod launch;
pub mod packs;
pub mod process;
pub mod service;
pub mod store;

pub use service::LauncherService;
