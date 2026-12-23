//! The modulus and residues stay in their ordinary integer representation.
//! Small products fit in a native double-width integer. Wider products use
//! ruint's modular multiplication to retain the full precision.

use super::Base;
use ruint::Uint;

pub(super) fn word(bytes: &[u8]) -> u64 {
    match bytes.len() {
        4 => u32::from_le_bytes(bytes.try_into().unwrap()) as u64,
        8 => u64::from_le_bytes(bytes.try_into().unwrap()),
        _ => {
            let mut data = [0; 8];
            data[..bytes.len()].copy_from_slice(bytes);
            u64::from_le_bytes(data)
        }
    }
}

impl Base for u64 {
    fn decode(&self, bytes: &[u8]) -> Option<u64> {
        let x = word(bytes);
        (x < *self).then_some(x)
    }

    fn encode(value: &u64, bytes: &mut [u8]) {
        bytes.copy_from_slice(&value.to_le_bytes()[..bytes.len()]);
    }

    fn add(&self, a: &u64, b: &u64) -> u64 {
        // Compare before adding so the sum fits even for a 64-bit modulus.
        let gap = self - b;
        if *a >= gap { a - gap } else { a + b }
    }

    fn sub(&self, a: &u64, b: &u64) -> u64 {
        if a >= b { a - b } else { self - (b - a) }
    }

    fn mul(&self, a: &u64, b: &u64) -> u64 {
        self.add_mul(&0, a, b)
    }

    fn add_mul(&self, sum: &u64, a: &u64, b: &u64) -> u64 {
        // For canonical inputs, a*b + sum <= (p-1)*p, which fits in twice the modulus width.
        if *self <= u32::MAX as u64 {
            return (a * b + sum) % self;
        }
        let product = u128::from(*a) * u128::from(*b);
        ((product + u128::from(*sum)) % u128::from(*self)) as u64
    }
}

impl<const BITS: usize, const LIMBS: usize> Base for Uint<BITS, LIMBS> {
    fn decode(&self, bytes: &[u8]) -> Option<Self> {
        let x = Self::from_le_slice(bytes);
        (x < *self).then_some(x)
    }

    fn encode(value: &Self, bytes: &mut [u8]) {
        bytes.copy_from_slice(&value.as_le_bytes()[..bytes.len()]);
    }

    fn add(&self, a: &Self, b: &Self) -> Self {
        let (sum, carry) = a.overflowing_add(*b);
        if carry || sum >= *self { sum.wrapping_sub(*self) } else { sum }
    }

    fn sub(&self, a: &Self, b: &Self) -> Self {
        let (diff, borrow) = a.overflowing_sub(*b);
        if borrow { diff.wrapping_add(*self) } else { diff }
    }

    fn mul(&self, a: &Self, b: &Self) -> Self {
        a.mul_mod(*b, *self)
    }

    fn add_mul(&self, sum: &Self, a: &Self, b: &Self) -> Self {
        self.add(sum, &self.mul(a, b))
    }
}
