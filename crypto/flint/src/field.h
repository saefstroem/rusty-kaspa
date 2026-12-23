// FLINT also compiles its inline functions into the library. Expose those
// definitions to bindgen just as flint3-sys does for Unix.
#define FMPZ_INLINES_C
#define FMPZ_MOD_POLY_INLINES_C

#include <flint/fmpz.h>
#include <flint/fmpz_mod.h>
#include <flint/fmpz_mod_poly.h>

#if FLINT_BITS != 64 || !FLINT_USES_TLS
#error "Field arithmetic requires a 64-bit FLINT build with thread-local storage"
#endif
