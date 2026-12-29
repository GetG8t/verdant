//! Core primitives shared by every Verdant crate: errors, paths, storage, network,
//! content-addressed files, safe archive extraction and job bookkeeping.

pub mod archive;
pub mod cas;
pub mod config;
pub mod db;
pub mod error;
pub mod fsutil;
pub mod hash;
pub mod jobs;
pub mod model;
pub mod net;
pub mod path_guard;

pub use error::{Error, Result};
