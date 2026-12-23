// Parse Clang's intrinsic headers before FLINT defines its compatibility macros.
#include <intrin.h>

// FLINT also compiles its inline functions into the library. Expose those
// definitions to bindgen just as flint3-sys does for Unix.
#define FMPZ_INLINES_C
#define FMPZ_MOD_INLINES_C
#define NMOD_INLINES_C

#include <flint/fmpz.h>
#include <flint/fmpz_mod.h>
// Some MSVC intrinsics in inline bodies (e.g. _udiv128) have no Clang
// declaration. Only the signatures of the compiled functions are used here.
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wimplicit-function-declaration"
#include <flint/nmod.h>
#pragma clang diagnostic pop

#if FLINT_BITS != 64 || !FLINT_USES_TLS
#error "Field arithmetic requires a 64-bit FLINT build with thread-local storage"
#endif
