//! FLINT owns the coefficient storage. One field definition owns its context,
//! reduction polynomial and three reusable buffers for the operands and result.

use super::{FieldOp, MAX_MODULUS_BYTES};
use kaspa_flint_sys::{self as flint, fmpz_mod_ctx_struct as Context, fmpz_mod_poly_struct as Polynomial};

pub(super) struct Arithmetic {
    width: usize,
    ctx: Context,
    modulus: Polynomial,
    lhs: Polynomial,
    rhs: Polynomial,
    result: Polynomial,
}

impl Arithmetic {
    pub(super) fn new(p: &[u8], coefficients: &[u8]) -> Self {
        let width = p.len();
        let mut ctx = Context::default();
        let modulus = Integer::from_bytes(p);
        // SAFETY: Field::define checked p >= 2. FLINT copies it into the context.
        unsafe { flint::fmpz_mod_ctx_init(&mut ctx, &modulus.0) };

        let polynomial = || {
            let mut poly = Polynomial::default();
            // SAFETY: Each new polynomial uses the initialized context and is cleared in Drop.
            unsafe { flint::fmpz_mod_poly_init(&mut poly, &ctx) };
            poly
        };
        let mut field = Self { width, modulus: polynomial(), lhs: polynomial(), rhs: polynomial(), result: polynomial(), ctx };

        // Append the implicit leading 1. For scalars the polynomial is just x,
        // so the same FLINT operations work for all fields.
        load(&mut field.modulus, coefficients, width, &field.ctx);
        let degree = (coefficients.len() / width).max(1);
        // SAFETY: The degree is bounded by Field::define and 1 is canonical.
        unsafe { flint::fmpz_mod_poly_set_coeff_ui(&mut field.modulus, degree as _, 1, &field.ctx) };
        field
    }

    pub(super) fn apply(&mut self, op: FieldOp, a: &[u8], b: &[u8]) -> Vec<u8> {
        load(&mut self.lhs, a, self.width, &self.ctx);
        load(&mut self.rhs, b, self.width, &self.ctx);
        // SAFETY: All polynomials belong to this context, the output is distinct,
        // and the monic modulus always has an invertible leading coefficient.
        unsafe {
            match op {
                FieldOp::Add => flint::fmpz_mod_poly_add(&mut self.result, &self.lhs, &self.rhs, &self.ctx),
                FieldOp::Sub => flint::fmpz_mod_poly_sub(&mut self.result, &self.lhs, &self.rhs, &self.ctx),
                FieldOp::Mul => flint::fmpz_mod_poly_mulmod(&mut self.result, &self.lhs, &self.rhs, &self.modulus, &self.ctx),
            }
        }

        // FLINT trims high zero coefficients. Restore the script's fixed width.
        let mut out = vec![0; a.len().max(b.len())];
        let mut value = Integer::default();
        for (i, chunk) in out.chunks_exact_mut(self.width).enumerate() {
            // SAFETY: The getter returns zero for indices past the end of the polynomial.
            unsafe { flint::fmpz_mod_poly_get_coeff_fmpz(&mut value.0, &self.result, i as _, &self.ctx) };
            value.write_bytes(chunk);
        }
        out
    }
}

impl Drop for Arithmetic {
    fn drop(&mut self) {
        // SAFETY: Each polynomial is exclusively owned and cleared before its context.
        unsafe {
            for poly in [&mut self.modulus, &mut self.lhs, &mut self.rhs, &mut self.result] {
                flint::fmpz_mod_poly_clear(poly, &self.ctx);
            }
            flint::fmpz_mod_ctx_clear(&mut self.ctx);
        }
    }
}

fn load(poly: &mut Polynomial, bytes: &[u8], width: usize, ctx: &Context) {
    // SAFETY: Clear the previous coefficients, including any above the new degree.
    unsafe { flint::fmpz_mod_poly_zero(poly, ctx) };
    for (i, chunk) in bytes.chunks_exact(width).enumerate() {
        let coefficient = Integer::from_bytes(chunk);
        // SAFETY: The setter copies the initialized integer into the polynomial.
        unsafe { flint::fmpz_mod_poly_set_coeff_fmpz(poly, i as _, &coefficient.0, ctx) };
    }
}

// An fmpz may own a heap allocation even though its Rust binding is a machine word.
struct Integer(flint::fmpz);

impl Default for Integer {
    fn default() -> Self {
        let mut value = 0;
        // SAFETY: Initialize the integer once, paired with fmpz_clear in Drop.
        unsafe { flint::fmpz_init(&mut value) };
        Self(value)
    }
}

impl Drop for Integer {
    fn drop(&mut self) {
        // SAFETY: Integer exclusively owns this initialized fmpz.
        unsafe { flint::fmpz_clear(&mut self.0) };
    }
}

impl Integer {
    fn from_bytes(bytes: &[u8]) -> Self {
        CACHE.with(|_| {});
        let mut words = [0u64; MAX_MODULUS_BYTES / 8];
        let words = &mut words[..bytes.len().div_ceil(8)];
        assert!(!words.is_empty());
        for (word, chunk) in words.iter_mut().zip(bytes.chunks(8)) {
            let mut buf = [0; 8];
            buf[..chunk.len()].copy_from_slice(chunk);
            *word = u64::from_le_bytes(buf);
        }
        let mut value = Self::default();
        // SAFETY: FLINT copies this nonempty, least-significant-word-first slice.
        unsafe { flint::fmpz_set_ui_array(&mut value.0, words.as_ptr(), words.len() as _) };
        value
    }

    fn write_bytes(&self, out: &mut [u8]) {
        let mut words = [0u64; MAX_MODULUS_BYTES / 8];
        let words = &mut words[..out.len().div_ceil(8)];
        // SAFETY: A reduced coefficient fits in the modulus-width buffer.
        unsafe { flint::fmpz_get_ui_array(words.as_mut_ptr(), words.len() as _, &self.0) };
        for (word, chunk) in words.iter().zip(out.chunks_mut(8)) {
            chunk.copy_from_slice(&word.to_le_bytes()[..chunk.len()]);
        }
    }
}

// Release FLINT's per-thread cache of cleared integers when a worker exits.
struct ThreadCache;

thread_local! {
    static CACHE: ThreadCache = const { ThreadCache };
}

impl Drop for ThreadCache {
    fn drop(&mut self) {
        // SAFETY: This only cleans up unused storage for the current thread.
        unsafe { flint::flint_cleanup() };
    }
}
