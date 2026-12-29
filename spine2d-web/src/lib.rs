#![forbid(unsafe_code)]

//! Browser viewer for Spine 4.3 exports built on `spine2d-wgpu`.
//!
//! On WebAssembly, the viewer tries WebGPU first and falls back to WebGL2 on a backend
//! initialization or runtime graphics fault. Each backend connects on a fresh canvas. The viewer
//! mounts the canvas after a successful connection and uploads the active scene's atlas pages.

#[cfg(any(target_arch = "wasm32", test))]
mod viewer;

#[cfg(target_arch = "wasm32")]
mod web;
