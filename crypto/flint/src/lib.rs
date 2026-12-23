//! FLINT 3.6 bindings for the field opcodes. The bundled Unix bindings assume
//! a 64-bit C long. MSVC uses a 32-bit long even on x64, so we generate its
//! bindings from the same headers vcpkg installs with the static libraries.

#[cfg(all(unix, target_pointer_width = "64"))]
pub use flint3_sys::*;

#[cfg(all(target_arch = "x86_64", target_env = "msvc", target_vendor = "pc"))]
mod windows {
    // Bindgen uses C type names and compile-time subtraction to check struct layouts.
    #![allow(non_camel_case_types, clippy::arithmetic_side_effects)]

    include!(concat!(env!("OUT_DIR"), "/flint.rs"));

    // SAFETY: These are the same owning types marked Send and Sync by flint3-sys.
    // FLINT uses thread-local storage and a field's buffers are only mutated
    // through an exclusive reference.
    unsafe impl Send for fmpz_mod_ctx_struct {}
    unsafe impl Sync for fmpz_mod_ctx_struct {}
    unsafe impl Send for fmpz_mod_poly_struct {}
    unsafe impl Sync for fmpz_mod_poly_struct {}
}

#[cfg(all(target_arch = "x86_64", target_env = "msvc", target_vendor = "pc"))]
pub use windows::*;
