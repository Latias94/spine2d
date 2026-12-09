#[cfg(any(target_arch = "wasm32", test))]
mod viewer;

#[cfg(target_arch = "wasm32")]
mod web;
