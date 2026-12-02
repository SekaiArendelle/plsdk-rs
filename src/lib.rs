//! A Rust SDK for Physics-Lab-AR.
//!
//! The crate is organised as:
//!
//! - [`graph`] — generic undirected graph container used for wiring;
//! - [`model`] — circuit coordinates, elements, experiments and `.plsav` files;
//! - [`net`] — blocking HTTP client for the game API.

#[allow(unsafe_code)]
pub mod capi;
pub mod graph;
pub mod model;
pub mod net;
