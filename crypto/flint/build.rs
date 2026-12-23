use std::env;

fn main() {
    if env::var("TARGET").unwrap() == "x86_64-pc-windows-msvc" {
        #[cfg(windows)]
        build_windows();

        #[cfg(not(windows))]
        panic!("Building FLINT for MSVC requires a Windows host with Visual Studio and vcpkg");
    }
}

#[cfg(windows)]
fn build_windows() {
    use std::path::PathBuf;

    println!("cargo::rerun-if-changed=src/field.h");
    println!("cargo::rerun-if-env-changed=LIBCLANG_PATH");

    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let prefix = install_flint(&out.join("vcpkg_installed"));
    println!("cargo::rustc-link-search=native={}", prefix.join("lib").display());
    for lib in ["flint", "mpfr", "gmp", "pthreadVC3"] {
        println!("cargo::rustc-link-lib=static={lib}");
    }

    bindgen::Builder::default()
        .header("src/field.h")
        .clang_arg(format!("-I{}", prefix.join("include").display()))
        .allowlist_function("flint_cleanup")
        .allowlist_function("fmpz_(init|clear|set_ui_array|get_ui_array)")
        .allowlist_function("fmpz_mod_ctx_(init|clear)")
        .allowlist_function("fmpz_mod_(is_canonical|add|sub|mul|addmul)")
        .allowlist_function("nmod_(init|add|sub|mul|addmul)")
        .derive_default(true)
        .generate()
        .expect("Failed to generate FLINT bindings")
        .write_to_file(out.join("flint.rs"))
        .unwrap();
}

// The vcpkg port drives FLINT's CMake build and provisions its dependencies.
#[cfg(windows)]
fn install_flint(installed: &std::path::Path) -> std::path::PathBuf {
    use std::{path::PathBuf, process::Command};

    println!("cargo::rerun-if-changed=vcpkg.json");
    println!("cargo::rerun-if-changed=triplets");
    println!("cargo::rerun-if-env-changed=VCPKG_ROOT");
    println!("cargo::rerun-if-env-changed=VCPKG_INSTALLATION_ROOT");

    let vcpkg = env::var_os("VCPKG_ROOT")
        .or_else(|| env::var_os("VCPKG_INSTALLATION_ROOT"))
        .map_or_else(|| PathBuf::from("vcpkg.exe"), |root| PathBuf::from(root).join("vcpkg.exe"));
    let triplet = "x64-windows-kaspa";
    let status = Command::new(vcpkg)
        .args(["install", "--overlay-triplets=triplets", "--triplet", triplet, "--host-triplet", triplet])
        .arg(format!("--x-install-root={}", installed.display()))
        .status()
        .expect("Install vcpkg and set VCPKG_ROOT to its directory");
    assert!(status.success(), "vcpkg failed to install FLINT");
    installed.join(triplet)
}
