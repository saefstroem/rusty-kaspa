//! Polynomial arithmetic for targets without FLINT. Native tests also use
//! this as an independent reference for the FLINT implementation.

use super::FieldOp;
use num_bigint::BigUint;

pub(super) struct Arithmetic {
    modulus: BigUint,
    polynomial: Vec<BigUint>,
    width: usize,
}

fn coefficients(bytes: &[u8], width: usize) -> Vec<BigUint> {
    bytes.chunks_exact(width).map(BigUint::from_bytes_le).collect()
}

impl Arithmetic {
    pub(super) fn new(p: &[u8], polynomial: &[u8]) -> Self {
        Self { modulus: BigUint::from_bytes_le(p), polynomial: coefficients(polynomial, p.len()), width: p.len() }
    }

    pub(super) fn apply(&mut self, op: FieldOp, a: &[u8], b: &[u8]) -> Vec<u8> {
        let degree = a.len().max(b.len()) / self.width;
        let mut lhs = coefficients(a, self.width);
        let mut rhs = coefficients(b, self.width);
        lhs.resize(degree, BigUint::ZERO);
        rhs.resize(degree, BigUint::ZERO);

        let p = &self.modulus;
        let values: Vec<_> = match op {
            FieldOp::Add => lhs.iter().zip(&rhs).map(|(x, y)| (x + y) % p).collect(),
            FieldOp::Sub => lhs.iter().zip(&rhs).map(|(x, y)| (x + p - y) % p).collect(),
            FieldOp::Mul => self.multiply(&lhs, &rhs),
        };
        let mut out = vec![0; degree * self.width];
        for (value, chunk) in values.iter().zip(out.chunks_exact_mut(self.width)) {
            let bytes = value.to_bytes_le();
            chunk[..bytes.len()].copy_from_slice(&bytes);
        }
        out
    }

    fn multiply(&self, lhs: &[BigUint], rhs: &[BigUint]) -> Vec<BigUint> {
        let degree = lhs.len();
        let mut product = vec![BigUint::ZERO; 2 * degree - 1];
        for (i, x) in lhs.iter().enumerate() {
            for (j, y) in rhs.iter().enumerate() {
                product[i + j] += x * y;
            }
        }

        // Cancel each leading term by subtracting a multiple of the monic polynomial.
        let p = &self.modulus;
        for power in (degree..product.len()).rev() {
            let leading = &product[power] % p;
            for (i, c) in self.polynomial.iter().enumerate() {
                product[power - degree + i] += p - (&leading * c % p);
            }
        }
        product[..degree].iter().map(|x| x % p).collect()
    }
}
