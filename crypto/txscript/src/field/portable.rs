//! BigUint supplies the base arithmetic on targets without FLINT. Native
//! tests also use it as a reference for the FLINT coefficient operations.

use super::Base;
use num_bigint::BigUint;

impl Base for BigUint {
    type Element = BigUint;

    fn decode(&self, bytes: &[u8]) -> Option<BigUint> {
        let x = BigUint::from_bytes_le(bytes);
        (&x < self).then_some(x)
    }

    fn encode(value: &BigUint, bytes: &mut [u8]) {
        let encoded = value.to_bytes_le();
        bytes[..encoded.len()].copy_from_slice(&encoded);
    }

    fn add(&self, a: &BigUint, b: &BigUint) -> BigUint {
        (a + b) % self
    }

    fn sub(&self, a: &BigUint, b: &BigUint) -> BigUint {
        (a + self - b) % self
    }

    fn mul(&self, a: &BigUint, b: &BigUint) -> BigUint {
        a * b % self
    }

    fn add_mul(&self, sum: &BigUint, a: &BigUint, b: &BigUint) -> BigUint {
        (sum + a * b) % self
    }
}
