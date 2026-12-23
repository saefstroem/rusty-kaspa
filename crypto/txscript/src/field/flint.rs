//! FLINT supplies modular arithmetic for the base of every tower. A modulus
//! that fits in one word uses nmod. Wider ones use fmpz_mod with the same API.

use super::{Arithmetic, Base, MAX_MODULUS_BYTES, Tower, TxScriptError};
use kaspa_flint_sys as flint;

pub(super) fn arithmetic(p: &[u8], levels: &[u8]) -> Result<Box<dyn Arithmetic>, TxScriptError> {
    if p.len() <= 8 {
        let mut ctx = flint::nmod_t::default();
        // SAFETY: Field::define checked p >= 2. nmod_init stores no pointers.
        unsafe { flint::nmod_init(&mut ctx, word(p)) };
        Ok(Box::new(Tower::new(p.len(), ctx, levels)?))
    } else {
        let mut ctx = flint::fmpz_mod_ctx_struct::default();
        let modulus = Integer::from_bytes(p);
        // SAFETY: FLINT copies the validated modulus. Large owns this context.
        unsafe { flint::fmpz_mod_ctx_init(&mut ctx, &modulus.0) };
        Ok(Box::new(Tower::new(p.len(), Large(ctx), levels)?))
    }
}

fn word(bytes: &[u8]) -> u64 {
    let mut data = [0; 8];
    data[..bytes.len()].copy_from_slice(bytes);
    u64::from_le_bytes(data)
}

// nmod_t is passed by value in C. The Unix bindings omit Copy for all structs.
fn by_value(ctx: &flint::nmod_t) -> flint::nmod_t {
    flint::nmod_t { n: ctx.n, ninv: ctx.ninv, norm: ctx.norm }
}

// SAFETY: All operands below are canonical residues. They come from decode,
// zero initialization or a previous operation with the same modulus.
impl Base for flint::nmod_t {
    type Element = u64;

    fn decode(&self, bytes: &[u8]) -> Option<u64> {
        let x = word(bytes);
        (x < self.n).then_some(x)
    }

    fn encode(value: &u64, bytes: &mut [u8]) {
        bytes.copy_from_slice(&value.to_le_bytes()[..bytes.len()]);
    }

    fn add(&self, a: &u64, b: &u64) -> u64 {
        unsafe { flint::nmod_add(*a, *b, by_value(self)) }
    }

    fn sub(&self, a: &u64, b: &u64) -> u64 {
        unsafe { flint::nmod_sub(*a, *b, by_value(self)) }
    }

    fn mul(&self, a: &u64, b: &u64) -> u64 {
        unsafe { flint::nmod_mul(*a, *b, by_value(self)) }
    }

    fn add_mul(&self, sum: &u64, a: &u64, b: &u64) -> u64 {
        unsafe { flint::nmod_addmul(*sum, *a, *b, by_value(self)) }
    }
}

struct Large(flint::fmpz_mod_ctx_struct);

impl Drop for Large {
    fn drop(&mut self) {
        // SAFETY: This is the sole owner of the initialized context.
        unsafe { flint::fmpz_mod_ctx_clear(&mut self.0) };
    }
}

// SAFETY: Each operation reads canonical integers and writes to a fresh
// initialized integer. No output aliases an input or the context.
impl Base for Large {
    type Element = Integer;

    fn decode(&self, bytes: &[u8]) -> Option<Integer> {
        let x = Integer::from_bytes(bytes);
        (unsafe { flint::fmpz_mod_is_canonical(&x.0, &self.0) } != 0).then_some(x)
    }

    fn encode(value: &Integer, bytes: &mut [u8]) {
        value.write_bytes(bytes);
    }

    fn add(&self, a: &Integer, b: &Integer) -> Integer {
        let mut out = Integer::default();
        unsafe { flint::fmpz_mod_add(&mut out.0, &a.0, &b.0, &self.0) };
        out
    }

    fn sub(&self, a: &Integer, b: &Integer) -> Integer {
        let mut out = Integer::default();
        unsafe { flint::fmpz_mod_sub(&mut out.0, &a.0, &b.0, &self.0) };
        out
    }

    fn mul(&self, a: &Integer, b: &Integer) -> Integer {
        let mut out = Integer::default();
        unsafe { flint::fmpz_mod_mul(&mut out.0, &a.0, &b.0, &self.0) };
        out
    }

    fn add_mul(&self, sum: &Integer, a: &Integer, b: &Integer) -> Integer {
        let mut out = Integer::default();
        unsafe { flint::fmpz_mod_addmul(&mut out.0, &sum.0, &a.0, &b.0, &self.0) };
        out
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
