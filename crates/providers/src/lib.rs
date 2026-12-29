//! External service providers. Each module is independent of the UI and
//! receives a shared `HttpClient` for pooling and ETag caching.

pub mod auth;
pub mod curseforge;
pub mod java;
pub mod loaders;
pub mod modrinth;
pub mod mojang;
pub mod mrpack;
pub mod skins;
