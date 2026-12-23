set(VCPKG_TARGET_ARCHITECTURE x64)
set(VCPKG_LIBRARY_LINKAGE static)
set(VCPKG_BUILD_TYPE release)

# Match Cargo's CRT even when a downstream build overrides .cargo/config.toml.
set(VCPKG_ENV_PASSTHROUGH CARGO_CFG_TARGET_FEATURE)
if("$ENV{CARGO_CFG_TARGET_FEATURE}" MATCHES "crt-static")
    set(VCPKG_CRT_LINKAGE static)
else()
    set(VCPKG_CRT_LINKAGE dynamic)
endif()

if(PORT STREQUAL "flint")
    # FLINT otherwise enables AVX2 whenever the compiler accepts /arch:AVX2.
    set(VCPKG_CMAKE_CONFIGURE_OPTIONS -DENABLE_AVX2=OFF)
endif()
