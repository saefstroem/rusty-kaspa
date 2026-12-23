//! FIELD_DEFINE consumes a modulus p and a list of extension levels. Each
//! level starts with a degree k, followed by k coefficients from the previous
//! level. These specify x^k = r₀ + r₁x + … + rₖ₋₁x^(k−1). An empty list
//! defines Z/p. Base coefficients use the byte width of p, little-endian.
//!
//! For example, the levels [2, -1, 0] and [2, (2, 1), (0, 0)] give i² = -1
//! and u² = 2 + i. With the four-byte M31 modulus the same definition accepts
//! M31 (4 bytes), CM31 (8) and QM31 (16). A shorter operand acts as a
//! constant at each higher level. Results keep the wider operand's width.
//!
//! Composite moduli and reducible polynomials give quotient rings. None of
//! the opcodes require division, primality or irreducibility.

use crate::TxScriptError;
use smallvec::SmallVec;

cfg_if::cfg_if! {
    if #[cfg(any(
        all(unix, target_pointer_width = "64"),
        all(target_arch = "x86_64", target_env = "msvc", target_vendor = "pc")
    ))] {
        mod flint;
        use flint::arithmetic;

        #[cfg(test)]
        mod portable;
    } else {
        mod portable;
        fn arithmetic(p: &[u8], levels: &[u8]) -> Result<Box<dyn Arithmetic>, TxScriptError> {
            Ok(Box::new(Tower::new(p.len(), num_bigint::BigUint::from_bytes_le(p), levels)?))
        }
    }
}

const MAX_MODULUS_BYTES: usize = 512;
const MAX_DEGREE: usize = 255;

#[derive(Clone, Copy, Debug)]
pub enum FieldOp {
    Add,
    Sub,
    Mul,
}

pub struct Field(Box<dyn Arithmetic>);

fn invalid(reason: &str) -> TxScriptError {
    TxScriptError::InvalidState(reason.to_owned())
}

impl Field {
    pub fn define(p: &[u8], levels: &[u8]) -> Result<Self, TxScriptError> {
        if p.is_empty() || p.len() > MAX_MODULUS_BYTES || p.last() == Some(&0) || p == [1] {
            return Err(invalid("expected a minimally encoded modulus between 2 and 2^4096 - 1"));
        }
        Ok(Self(arithmetic(p, levels)?))
    }

    pub fn apply(&mut self, op: FieldOp, a: &[u8], b: &[u8]) -> Result<Vec<u8>, TxScriptError> {
        self.0.apply(op, a, b)
    }

    pub fn define_units(p: &[u8], levels_len: usize) -> u64 {
        let limbs = p.len().div_ceil(8) as u64;
        let coefficients = levels_len.div_ceil(p.len().max(1)) as u64;
        6_000 * limbs * limbs + coefficients * (500 + 25 * limbs * limbs)
    }

    pub fn units(&self, op: FieldOp, width: usize) -> Result<u64, TxScriptError> {
        self.0.units(op, width)
    }
}

// Select the coefficient representation once per definition. All operations
// inside the tower are statically dispatched, including recursive products.
trait Arithmetic: Send + Sync {
    fn units(&self, op: FieldOp, width: usize) -> Result<u64, TxScriptError>;
    fn apply(&mut self, op: FieldOp, a: &[u8], b: &[u8]) -> Result<Vec<u8>, TxScriptError>;
}

trait Base: Send + Sync {
    type Element: Default + Send + Sync;

    fn decode(&self, bytes: &[u8]) -> Option<Self::Element>;
    fn encode(value: &Self::Element, bytes: &mut [u8]);
    fn add(&self, a: &Self::Element, b: &Self::Element) -> Self::Element;
    fn sub(&self, a: &Self::Element, b: &Self::Element) -> Self::Element;
    fn mul(&self, a: &Self::Element, b: &Self::Element) -> Self::Element;
    fn add_mul(&self, sum: &Self::Element, a: &Self::Element, b: &Self::Element) -> Self::Element;
}

// Keep the coefficients of small extensions inline, including all of Stwo's fields.
type Coefficients<E> = SmallVec<[E; 4]>;

struct Tower<B: Base> {
    base: B,
    width: usize,
    levels: Vec<Level<B::Element>>,
    lhs: Coefficients<B::Element>,
    rhs: Coefficients<B::Element>,
    result: Coefficients<B::Element>,
}

struct Level<E> {
    width: usize,
    stride: usize,                        // base coefficients in one element of the preceding level
    terms: Vec<(usize, Coefficients<E>)>, // nonzero coefficients of r, with their powers
    products: u64,
    high: Coefficients<E>, // scratch for powers k through 2k−2
}

fn zeros<E: Default>(len: usize) -> Coefficients<E> {
    std::iter::repeat_with(E::default).take(len).collect()
}

fn decode<B: Base>(base: &B, width: usize, bytes: &[u8], out: &mut [B::Element]) -> Result<(), TxScriptError> {
    for (chunk, slot) in bytes.chunks_exact(width).zip(out) {
        *slot = base.decode(chunk).ok_or_else(|| invalid("field element is not canonical"))?;
    }
    Ok(())
}

impl<B: Base> Tower<B> {
    fn new(width: usize, base: B, mut descriptor: &[u8]) -> Result<Self, TxScriptError> {
        let mut levels = vec![];
        let mut degree = 1;
        let mut products = 1;
        while let Some((&k, rest)) = descriptor.split_first() {
            let k = k as usize;
            let stride = degree;
            degree *= k;
            if k < 2 || degree > MAX_DEGREE {
                return Err(invalid("expected an extension of degree at least 2 and total degree at most 255"));
            }
            let (polynomial, tail) = rest.split_at_checked(degree * width).ok_or_else(|| invalid("truncated field extension"))?;
            let mut terms = vec![];
            for (power, coefficient) in polynomial.chunks_exact(stride * width).enumerate() {
                if coefficient.iter().any(|&byte| byte != 0) {
                    let mut value = zeros(stride);
                    decode(&base, width, coefficient, &mut value)?;
                    terms.push((power, value));
                }
            }
            // k² products for convolution, then one per nonzero term for each high power.
            products *= (k * k + (k - 1) * terms.len()) as u64;
            levels.push(Level { width: polynomial.len(), stride, terms, products, high: zeros(degree - stride) });
            descriptor = tail;
        }
        Ok(Self { base, width, levels, lhs: zeros(degree), rhs: zeros(degree), result: zeros(degree) })
    }

    fn depth(&self, width: usize) -> Result<usize, TxScriptError> {
        if width == self.width {
            return Ok(0);
        }
        self.levels
            .iter()
            .position(|level| level.width == width)
            .map(|i| i + 1)
            .ok_or_else(|| invalid("operand width does not match the defined field"))
    }
}

impl<B: Base> Arithmetic for Tower<B> {
    fn units(&self, op: FieldOp, width: usize) -> Result<u64, TxScriptError> {
        let depth = self.depth(width)?;
        let degree = (width / self.width) as u64;
        let limbs = self.width.div_ceil(8) as u64;
        let price = |a: u64, b: u64, c: u64| a + b * limbs + c * limbs * limbs;
        // Charge for the wider level even when the other operand is a scalar.
        Ok(match op {
            FieldOp::Add | FieldOp::Sub => 1_060 + degree * price(435, 58, 59),
            FieldOp::Mul => {
                let products = self.levels[..depth].last().map_or(1, |level| level.products);
                1_020 + degree * price(540, 92, 55) + products * price(72, 23, 25)
            }
        })
    }

    fn apply(&mut self, op: FieldOp, a: &[u8], b: &[u8]) -> Result<Vec<u8>, TxScriptError> {
        let (left, right) = (self.depth(a.len())?, self.depth(b.len())?);
        let len = a.len().max(b.len());
        let degree = len / self.width;
        let lhs = &mut self.lhs[..degree];
        let rhs = &mut self.rhs[..degree];
        let result = &mut self.result[..degree];
        decode(&self.base, self.width, a, lhs)?;
        decode(&self.base, self.width, b, rhs)?;
        match op {
            FieldOp::Add | FieldOp::Sub => {
                lhs[a.len() / self.width..].fill_with(Default::default);
                rhs[b.len() / self.width..].fill_with(Default::default);
                for ((x, y), z) in lhs.iter().zip(rhs.iter()).zip(result.iter_mut()) {
                    *z = if matches!(op, FieldOp::Add) { self.base.add(x, y) } else { self.base.sub(x, y) };
                }
            }
            FieldOp::Mul => {
                // A lower-level element scales each coefficient of the wider one.
                // This handles scalar products and CM31 × QM31 without zero padding.
                let (short, wide) = if left <= right { (lhs, rhs) } else { (rhs, lhs) };
                let n = a.len().min(b.len()) / self.width;
                if n == 1 {
                    for (x, out) in wide.iter().zip(result.iter_mut()) {
                        *out = self.base.mul(&short[0], x);
                    }
                } else {
                    let levels = &mut self.levels[..left.min(right)];
                    result.fill_with(Default::default);
                    for (x, out) in wide.chunks_exact(n).zip(result.chunks_exact_mut(n)) {
                        add_product(&self.base, levels, out, &short[..n], x);
                    }
                }
            }
        }
        let mut bytes = vec![0; len];
        for (value, chunk) in result.iter().zip(bytes.chunks_exact_mut(self.width)) {
            B::encode(value, chunk);
        }
        Ok(bytes)
    }
}

// Accumulate a product of two elements from the same level. At the bottom
// of the tower, FLINT can multiply and accumulate in a single call.
#[inline]
fn add_product<B: Base>(base: &B, levels: &mut [Level<B::Element>], out: &mut [B::Element], x: &[B::Element], y: &[B::Element]) {
    match (x, y) {
        ([a], [b]) => out[0] = base.add_mul(&out[0], a, b),
        ([a, b], [c, d]) => {
            // (a + bx)(c + dx) = ac + (ad + bc)x + bd r(x).
            out[0] = base.add_mul(&out[0], a, c);
            out[1] = base.add_mul(&base.add_mul(&out[1], a, d), b, c);
            let high = base.mul(b, d);
            for (power, coefficient) in &levels[0].terms {
                out[*power] = base.add_mul(&out[*power], &high, &coefficient[0]);
            }
        }
        _ => add_polynomial_product(base, levels, out, x, y),
    }
}

fn add_polynomial_product<B: Base>(
    base: &B,
    levels: &mut [Level<B::Element>],
    out: &mut [B::Element],
    x: &[B::Element],
    y: &[B::Element],
) {
    let (level, lower) = levels.split_last_mut().unwrap();
    let stride = level.stride;
    let high = &mut level.high;
    high.fill_with(Default::default);

    // Accumulate low powers directly into the result and keep high powers
    // in this level's scratch buffer until they can be reduced.
    for (i, a) in x.chunks_exact(stride).enumerate() {
        for (j, b) in y.chunks_exact(stride).enumerate() {
            let target = coefficient(out, high, stride, i + j);
            add_product(base, lower, target, a, b);
        }
    }

    // Replace x^(k+i) with x^i r(x), highest power first. Each replacement
    // can only contribute to lower powers, including still-unreduced ones.
    for i in (0..high.len() / stride).rev() {
        let (pending, leading) = high.split_at_mut(i * stride);
        for (power, term) in &level.terms {
            let target = coefficient(out, pending, stride, i + power);
            add_product(base, lower, target, &leading[..stride], term);
        }
    }
}

fn coefficient<'a, E>(low: &'a mut [E], high: &'a mut [E], stride: usize, power: usize) -> &'a mut [E] {
    let offset = power * stride;
    if offset < low.len() { &mut low[offset..][..stride] } else { &mut high[offset - low.len()..][..stride] }
}

#[cfg(test)]
mod tests {
    use super::*;
    use num_bigint::BigUint;
    use rand::{Rng, SeedableRng, rngs::StdRng};

    const P: u32 = (1 << 31) - 1;

    fn m31_levels() -> Vec<u8> {
        [&[2u8][..], &enc(&[P - 1, 0]), &[2], &enc(&[2, 1, 0, 0])].concat()
    }

    fn m31_tower() -> Field {
        Field::define(&P.to_le_bytes(), &m31_levels()).unwrap()
    }

    fn enc(limbs: &[u32]) -> Vec<u8> {
        limbs.iter().flat_map(|l| l.to_le_bytes()).collect()
    }

    #[test]
    fn matches_stwo_field_arithmetic() {
        let mut f = m31_tower();
        let vectors: serde_json::Value = serde_json::from_str(include_str!("../test-data/stwo/qm31_vectors.json")).unwrap();
        let bytes = |v: &serde_json::Value| crate::hex::decode(v.as_str().unwrap()).unwrap();
        for v in vectors.as_array().unwrap() {
            let (a, b) = (bytes(&v["a"]), bytes(&v["b"]));
            assert_eq!(f.apply(FieldOp::Add, &a, &b).unwrap(), bytes(&v["add"]), "add {v}");
            assert_eq!(f.apply(FieldOp::Sub, &a, &b).unwrap(), bytes(&v["sub"]), "sub {v}");
            assert_eq!(f.apply(FieldOp::Mul, &a, &b).unwrap(), bytes(&v["mul"]), "mul {v}");
            if !v["inv"].is_null() {
                assert_eq!(
                    f.apply(FieldOp::Mul, &a, &bytes(&v["inv"])).unwrap(),
                    [enc(&[1]), vec![0; a.len() - 4]].concat(),
                    "inv {v}"
                );
            }
        }
        assert_eq!(vectors.as_array().unwrap().len(), 480);
    }

    #[test]
    fn widths_follow_the_tower() {
        let mut f = m31_tower();
        let i = enc(&[0, 1]);
        let u = enc(&[0, 0, 1, 0]);
        // Alternate widths to exercise the same definition and its reusable buffers.
        assert_eq!(f.apply(FieldOp::Mul, &u, &u).unwrap(), enc(&[2, 1, 0, 0]));
        assert_eq!(f.apply(FieldOp::Mul, &i, &i).unwrap(), enc(&[P - 1, 0]));
        assert_eq!(f.apply(FieldOp::Mul, &enc(&[2]), &enc(&[1 << 30])).unwrap(), enc(&[1]));
        assert_eq!(f.apply(FieldOp::Mul, &enc(&[3]), &enc(&[1, 2, 3, 4])).unwrap(), enc(&[3, 6, 9, 12]));
        assert_eq!(f.apply(FieldOp::Mul, &i, &u).unwrap(), enc(&[0, 0, 0, 1]));
        assert_eq!(f.apply(FieldOp::Sub, &i, &u).unwrap(), enc(&[0, 1, P - 1, 0]));
        assert_eq!(f.apply(FieldOp::Sub, &u, &i).unwrap(), enc(&[0, P - 1, 1, 0]));
    }

    #[test]
    fn mixed_scalar_mul_matches_padded_operands() {
        let mut f = m31_tower();
        let mut mul = |a: &[u8], b: &[u8]| f.apply(FieldOp::Mul, a, b).unwrap();
        let coefficients = [1 << 30, P - 1, 0, 2];
        for degree in [2, 4] {
            let extension = enc(&coefficients[..degree]);
            for value in [0, 1, 3, P - 1] {
                let scalar = enc(&[value]);
                let mut padded = scalar.clone();
                padded.resize(extension.len(), 0);
                assert_eq!(mul(&scalar, &extension), mul(&padded, &extension));
                assert_eq!(mul(&extension, &scalar), mul(&extension, &padded));
            }
        }
    }

    #[test]
    fn mixed_operations_reject_invalid_operands_in_either_order() {
        let mut f = m31_tower();
        let zero = enc(&[0]);
        for invalid in [vec![], vec![0; 3], vec![0; 12], vec![0; 20], enc(&[P]), enc(&[0, P]), enc(&[1, 2, 3, P])] {
            for op in [FieldOp::Add, FieldOp::Sub, FieldOp::Mul] {
                // Even multiplication by zero must check the other operand.
                assert!(f.apply(op, &zero, &invalid).is_err());
                assert!(f.apply(op, &invalid, &zero).is_err());
            }
        }
        for width in [0, 3, 12, 20] {
            assert!(f.units(FieldOp::Mul, width).is_err());
        }
    }

    #[test]
    fn scalar_and_polynomial_operands_can_alternate() {
        let mut field = Field::define(&[7], &[2, 6, 0]).unwrap();
        // x² = -1. The second operation must discard both previous x coefficients.
        assert_eq!(field.apply(FieldOp::Mul, &[0, 1], &[0, 1]).unwrap(), [6, 0]);
        assert_eq!(field.apply(FieldOp::Mul, &[2], &[3]).unwrap(), [6]);
        assert_eq!(field.apply(FieldOp::Sub, &[2], &[3, 4]).unwrap(), [6, 3]);
        assert_eq!(field.apply(FieldOp::Add, &[3, 4], &[4, 3]).unwrap(), [0, 0]);
        assert_eq!(field.apply(FieldOp::Mul, &[2, 3], &[0]).unwrap(), [0, 0]);
    }

    fn encode(p: &BigUint, coefficients: &[BigUint]) -> Vec<u8> {
        let width = (p.bits() as usize).div_ceil(8);
        let mut bytes = vec![0; coefficients.len() * width];
        for (coefficient, chunk) in coefficients.iter().zip(bytes.chunks_exact_mut(width)) {
            let encoded = coefficient.to_bytes_le();
            chunk[..encoded.len()].copy_from_slice(&encoded);
        }
        bytes
    }

    fn random_element(rng: &mut StdRng, p: &BigUint, degree: usize) -> Vec<u8> {
        let width = (p.bits() as usize).div_ceil(8);
        let mut bytes = vec![0; width + 8];
        let coefficients: Vec<_> = (0..degree)
            .map(|_| {
                rng.fill(bytes.as_mut_slice());
                BigUint::from_bytes_le(&bytes) % p
            })
            .collect();
        encode(p, &coefficients)
    }

    // Each block of `degree` base coefficients is one element of the previous level.
    fn random_tower(rng: &mut StdRng, p: &BigUint, shape: &[u8], sparse: bool) -> (Vec<u8>, Vec<usize>) {
        let mut levels = Vec::new();
        let mut degrees = vec![1];
        let mut degree = 1;
        for &k in shape {
            let mut terms = random_element(rng, p, degree * usize::from(k));
            if sparse {
                // Retain just the constant term, which can itself be an extension element.
                let block = terms.len() / usize::from(k);
                terms[block..].fill(0);
            }
            levels.push(k);
            levels.extend(terms);
            degree *= usize::from(k);
            degrees.push(degree);
        }
        (levels, degrees)
    }

    #[test]
    fn random_towers_obey_ring_laws() {
        let two = BigUint::from(2u8);
        let moduli: Vec<_> = [2u64, 3, 6, 15, 251, 256, 65537, P as u64, 15 * (1 << 27) + 1, 0xffff_ffff_0000_0001, u64::MAX - 58]
            .into_iter()
            .map(BigUint::from)
            .chain([two.pow(64) + 1u8, two.pow(127) - 1u8, two.pow(255) - 19u8, two.pow(100) + 277u32, two.pow(521) - 1u8])
            .collect();
        let mut rng = StdRng::seed_from_u64(42);
        for p in &moduli {
            for shape in [&[][..], &[2], &[3], &[4], &[6], &[9], &[12], &[2, 2], &[3, 3], &[3, 2], &[2, 3, 2]] {
                for sparse in [false, true] {
                    let (levels, degrees) = random_tower(&mut rng, p, shape, sparse);
                    let mut field = Field::define(&p.to_bytes_le(), &levels).unwrap();
                    let mut op = |op, a: &[u8], b: &[u8]| field.apply(op, a, b).unwrap();
                    let (add, sub, mul) = (FieldOp::Add, FieldOp::Sub, FieldOp::Mul);
                    for d in degrees {
                        let (a, b, c) =
                            (random_element(&mut rng, p, d), random_element(&mut rng, p, d), random_element(&mut rng, p, d));
                        let (ab, bc) = (op(add, &a, &b), op(add, &b, &c));
                        let (a_times_b, b_times_c) = (op(mul, &a, &b), op(mul, &b, &c));
                        assert_eq!(ab, op(add, &b, &a), "p {p}, degree {d}");
                        assert_eq!(a_times_b, op(mul, &b, &a), "p {p}, degree {d}");
                        assert_eq!(op(add, &ab, &c), op(add, &a, &bc), "p {p}, degree {d}");
                        assert_eq!(op(mul, &a_times_b, &c), op(mul, &a, &b_times_c), "p {p}, degree {d}");
                        let a_times_c = op(mul, &a, &c);
                        assert_eq!(op(mul, &a, &bc), op(add, &a_times_b, &a_times_c), "p {p}, degree {d}");
                        let a_minus_b = op(sub, &a, &b);
                        assert_eq!(op(add, &a_minus_b, &b), a, "p {p}, degree {d}");
                        let mut one = vec![0; a.len()];
                        one[0] = 1;
                        assert_eq!(op(mul, &a, &one), a, "p {p}, degree {d}");
                        let scalar = random_element(&mut rng, p, 1);
                        let mut padded = scalar.clone();
                        padded.resize(a.len(), 0);
                        assert_eq!(op(mul, &scalar, &a), op(mul, &padded, &a), "p {p}, degree {d}");
                        assert_eq!(op(sub, &a, &scalar), op(sub, &a, &padded), "p {p}, degree {d}");
                    }
                }
            }
        }
    }

    #[test]
    fn matches_arkworks_bn254_towers() {
        use ark_bn254::{Fq, Fq2, Fq2Config, Fq6, Fq6Config, Fq12, Fq12Config};
        use ark_ff::{BigInteger, Fp2Config, Fp6Config, Fp12Config, PrimeField, UniformRand, Zero};
        let fq = |x: &Fq| {
            let mut b = x.into_bigint().to_bytes_le();
            b.resize(32, 0);
            b
        };
        let fq2 = |x: &Fq2| [fq(&x.c0), fq(&x.c1)].concat();
        let fq6 = |x: &Fq6| [fq2(&x.c0), fq2(&x.c1), fq2(&x.c2)].concat();
        let fq12 = |x: &Fq12| [fq6(&x.c0), fq6(&x.c1)].concat();
        let levels = [
            vec![2],
            fq(&Fq2Config::NONRESIDUE),
            vec![0; 32],
            vec![3],
            fq2(&Fq6Config::NONRESIDUE),
            vec![0; 128],
            vec![2],
            fq6(&Fq12Config::NONRESIDUE),
            vec![0; 192],
        ]
        .concat();
        let mut f = Field::define(&Fq::MODULUS.to_bytes_le(), &levels).unwrap();
        let mut rng = StdRng::seed_from_u64(7);
        for _ in 0..20 {
            let (a, b, s) = (Fq12::rand(&mut rng), Fq12::rand(&mut rng), Fq::rand(&mut rng));
            assert_eq!(f.apply(FieldOp::Add, &fq12(&a), &fq12(&b)).unwrap(), fq12(&(a + b)));
            assert_eq!(f.apply(FieldOp::Sub, &fq12(&a), &fq12(&b)).unwrap(), fq12(&(a - b)));
            assert_eq!(f.apply(FieldOp::Mul, &fq12(&a), &fq12(&b)).unwrap(), fq12(&(a * b)));
            assert_eq!(f.apply(FieldOp::Mul, &fq6(&a.c0), &fq6(&b.c1)).unwrap(), fq6(&(a.c0 * b.c1)));
            assert_eq!(f.apply(FieldOp::Mul, &fq2(&a.c0.c2), &fq2(&b.c1.c1)).unwrap(), fq2(&(a.c0.c2 * b.c1.c1)));
            let lifted = Fq12::new(a.c0, Fq6::zero());
            assert_eq!(f.apply(FieldOp::Mul, &fq6(&a.c0), &fq12(&b)).unwrap(), fq12(&(lifted * b)));
            let lifted = Fq12::new(Fq6::new(Fq2::new(s, Fq::zero()), Fq2::zero(), Fq2::zero()), Fq6::zero());
            assert_eq!(f.apply(FieldOp::Mul, &fq(&s), &fq12(&a)).unwrap(), fq12(&(lifted * a)));
        }
    }

    #[test]
    fn matches_risc0_baby_bear_extension() {
        use risc0_core::field::baby_bear::{Elem, ExtElem, P as BP};
        let enc = |x: &ExtElem| x.elems().iter().flat_map(|e| e.as_u32().to_le_bytes()).collect::<Vec<u8>>();
        let mut f = Field::define(&BP.to_le_bytes(), &[&[4u8][..], &self::enc(&[BP - 11, 0, 0, 0])].concat()).unwrap();
        let mut rng = StdRng::seed_from_u64(9);
        let mut random = || {
            ExtElem::new(
                Elem::new(rng.gen_range(0..BP)),
                Elem::new(rng.gen_range(0..BP)),
                Elem::new(rng.gen_range(0..BP)),
                Elem::new(rng.gen_range(0..BP)),
            )
        };
        for _ in 0..200 {
            let (a, b) = (random(), random());
            assert_eq!(f.apply(FieldOp::Add, &enc(&a), &enc(&b)).unwrap(), enc(&(a + b)));
            assert_eq!(f.apply(FieldOp::Sub, &enc(&a), &enc(&b)).unwrap(), enc(&(a - b)));
            assert_eq!(f.apply(FieldOp::Mul, &enc(&a), &enc(&b)).unwrap(), enc(&(a * b)));
        }
    }

    // The modulus of the base field of BLS12-381 in hexadecimal. See RFC 9380, section 8.8.1.
    const BLS12_381_P: &[u8] = b"1a0111ea397fe69a4b1ba7b6434bacd764774b84f38512bf6730d2a0f6b0f6241eabfffeb153ffffb9feffffffffaaab";

    #[cfg(any(all(unix, target_pointer_width = "64"), all(target_arch = "x86_64", target_env = "msvc", target_vendor = "pc")))]
    #[test]
    fn every_size_agrees_with_the_biguint_reference() {
        let (one, two) = (BigUint::from(1u8), BigUint::from(2u8));
        let mut rng = StdRng::seed_from_u64(13);
        let mut moduli: Vec<_> =
            [2u64, 3, 6, 15, P as u64, 15 * (1 << 27) + 1, 0xffff_ffff_0000_0001].into_iter().map(BigUint::from).collect();
        moduli.extend([two.pow(255) - 19u8, BigUint::parse_bytes(BLS12_381_P, 16).unwrap()]);
        for bits in [8, 64, 128, 192, 256, 320, 384, 448, 512, 576, 640, 768, 896, 1024, 1280, 1536, 1792, 2048, 3072, 3584] {
            moduli.extend([two.pow(bits) - 1u8, two.pow(bits), two.pow(bits) + 1u8]);
        }
        moduli.push(two.pow(4096) - 1u8);
        for bits in [65, 100, 191, 254, 321, 383, 500, 521, 700, 1000] {
            let mut bytes = [0u8; 128];
            rng.fill(&mut bytes);
            let high_bit = two.pow(bits - 1);
            moduli.push((BigUint::from_bytes_le(&bytes) % &high_bit) | high_bit | &one);
        }
        for p in &moduli {
            let modulus = p.to_bytes_le();
            let edges = [BigUint::ZERO, one.clone(), p - 1u8];
            // Keep the largest moduli practical in debug builds.
            let (shapes, rounds): (&[&[u8]], usize) = if p.bits() <= 512 {
                (&[&[2], &[3], &[4], &[6], &[12], &[2, 2], &[2, 3, 2]], 30)
            } else {
                (&[&[2], &[12], &[2, 3]], 12)
            };
            for &shape in shapes {
                let (levels, degrees) = random_tower(&mut rng, p, shape, false);
                let mut field = Field::define(&modulus, &levels).unwrap();
                let mut reference = Tower::new(modulus.len(), p.clone(), &levels).unwrap();
                for &left in &degrees {
                    for &right in &degrees {
                        for i in 0..rounds {
                            // Start with the nine pairs from {0, 1, p-1}².
                            let mut sample = |k: usize, count: usize| {
                                if i < 9 { encode(p, &vec![edges[k % 3].clone(); count]) } else { random_element(&mut rng, p, count) }
                            };
                            let (a, b) = (sample(i / 3, left), sample(i, right));
                            for op in [FieldOp::Add, FieldOp::Sub, FieldOp::Mul] {
                                assert_eq!(
                                    field.apply(op, &a, &b).unwrap(),
                                    reference.apply(op, &a, &b).unwrap(),
                                    "p {p}, tower {shape:?}, degrees {left} and {right}, {op:?}"
                                );
                            }
                        }
                    }
                }
                for invalid in [&modulus[..], &vec![0xff; modulus.len()]] {
                    assert!(field.apply(FieldOp::Add, invalid, &vec![0; modulus.len()]).is_err(), "p {p}");
                }
            }
        }
    }

    #[test]
    fn rejects_an_unsupported_modulus() {
        let two = BigUint::from(2u8);
        let too_large = [two.pow(4096) + 1u8, two.pow(8192) - 1u8];
        for p in [&[][..], &[0], &[1], &[3, 0]] {
            assert!(Field::define(p, &[]).is_err());
        }
        for p in too_large {
            assert!(Field::define(&p.to_bytes_le(), &[]).is_err(), "p {p}");
        }
    }

    #[test]
    fn rejects_invalid_definitions_and_operands() {
        for levels in
            [&[0][..], &[1, 3], &[2], &[2, 1], &[2, 7, 0], &[2, 6, 0, 1, 0, 0], &[2, 6, 0, 2, 2, 1, 0], &[2, 6, 0, 2, 2, 1, 7, 0]]
        {
            assert!(Field::define(&[7], levels).is_err(), "levels {levels:?}");
        }

        // Two bytes per coefficient, with the high byte required even for zero.
        assert!(Field::define(&[1, 1], &[2, 0, 1, 0]).is_err());
        let mut field = Field::define(&[1, 1], &[2, 0, 1, 0, 0]).unwrap();
        for invalid in [&[][..], &[1], &[1, 0, 0], &[1, 1], &[0, 0, 0, 2]] {
            assert!(field.apply(FieldOp::Add, invalid, &[1, 0]).is_err());
            assert!(field.apply(FieldOp::Sub, &[1, 0], invalid).is_err());
        }
        // 256 is canonical modulo 257, despite its zero low byte.
        assert_eq!(field.apply(FieldOp::Mul, &[0, 1], &[0, 1]).unwrap(), [1, 0]);
    }

    #[test]
    fn prices_follow_the_size_of_the_modulus() {
        let two = BigUint::from(2u8);
        // The modulus, then the prices of an addition, of a multiplication and of the definition of Z_p.
        let cases = [
            (BigUint::from(3u8), 1_612, 1_827, 6_000),
            (BigUint::from(P), 1_612, 1_827, 6_000),
            (two.pow(64) - 1u8, 1_612, 1_827, 6_000),
            (two.pow(64) + 1u8, 1_847, 2_182, 24_000),
            (two.pow(255) - 19u8, 2_671, 3_372, 96_000),
            (BigUint::parse_bytes(BLS12_381_P, 16).unwrap(), 3_967, 5_202, 216_000),
            (two.pow(385) + 1u8, 4_792, 6_357, 294_000),
            (two.pow(768) + 1u8, 12_220, 16_647, 1_014_000),
            (two.pow(4096) - 1u8, 246_871, 336_672, 24_576_000),
        ];
        for (p, add, mul, define) in cases {
            let bytes = p.to_bytes_le();
            let width = bytes.len();
            let field = Field::define(&bytes, &[]).unwrap();
            assert_eq!(field.units(FieldOp::Add, width).unwrap(), add, "p {p}");
            assert_eq!(field.units(FieldOp::Sub, width).unwrap(), add, "p {p}");
            assert_eq!(field.units(FieldOp::Mul, width).unwrap(), mul, "p {p}");
            assert_eq!(Field::define_units(&bytes, 0), define, "p {p}");
        }
        // A tower element has more than one base number. An element with 2 base numbers needs 5 base multiplications.
        // A QM31 element has 4 base numbers and needs 25 base multiplications.
        let qm31 = m31_tower();
        assert_eq!(qm31.units(FieldOp::Add, 8).unwrap(), 1_060 + 2 * 552);
        assert_eq!(qm31.units(FieldOp::Mul, 8).unwrap(), 1_020 + 2 * 687 + 5 * 120);
        assert_eq!(qm31.units(FieldOp::Sub, 16).unwrap(), 1_060 + 4 * 552);
        assert_eq!(qm31.units(FieldOp::Mul, 16).unwrap(), 1_020 + 4 * 687 + 25 * 120);
        // Two degree bytes and six coefficients occupy seven four-byte units.
        assert_eq!(Field::define_units(&P.to_le_bytes(), m31_levels().len()), 6_000 + 7 * 525);
    }

    #[test]
    fn quadratic_mul_handles_sparse_reduction_terms() {
        // (1 + 2*x)(3 + 4*x) = 3 + 10*x + 8*x^2 before reduction modulo 17.
        for (constant, linear, expected) in [(0, 0, [3u8, 10]), (5, 0, [9, 10]), (0, 7, [3, 15]), (5, 7, [9, 15])] {
            let mut f = Field::define(&[17], &[2, constant, linear]).unwrap();
            assert_eq!(f.apply(FieldOp::Mul, &[1, 2], &[3, 4]).unwrap(), expected, "reduction coefficients [{constant}, {linear}]");
        }
    }

    #[test]
    fn goldilocks_extension_matches_winterfell_formula() {
        const G: u64 = 0xffff_ffff_0000_0001;
        let mut f = Field::define(&G.to_le_bytes(), &[&[2u8][..], &(G - 2).to_le_bytes(), &1u64.to_le_bytes()].concat()).unwrap();
        let mul = |a: u64, b: u64| (a as u128 * b as u128 % G as u128) as u64;
        let add = |a: u64, b: u64| ((a as u128 + b as u128) % G as u128) as u64;
        let enc = |a: [u64; 2]| [a[0].to_le_bytes(), a[1].to_le_bytes()].concat();
        let mut rng = StdRng::seed_from_u64(5);
        for _ in 0..200 {
            let (a, b) = ([rng.gen_range(0..G), rng.gen_range(0..G)], [rng.gen_range(0..G), rng.gen_range(0..G)]);
            let high = mul(a[1], b[1]);
            let expected = [add(mul(a[0], b[0]), G - mul(2, high)), add(add(mul(a[0], b[1]), mul(a[1], b[0])), high)];
            assert_eq!(f.apply(FieldOp::Mul, &enc(a), &enc(b)).unwrap(), enc(expected));
        }
    }

    #[test]
    fn reduces_at_the_degree_limit() {
        // In characteristic two, x^d = 1 + x + ... + x^(d-1) for this modulus.
        let polynomial = [1; MAX_DEGREE];
        let levels = [&[MAX_DEGREE as u8][..], &polynomial].concat();
        let mut field = Field::define(&[2], &levels).unwrap();
        let mut x = [0; MAX_DEGREE];
        x[1] = 1;
        let mut highest = [0; MAX_DEGREE];
        highest[MAX_DEGREE - 1] = 1;
        assert_eq!(field.apply(FieldOp::Mul, &highest, &x).unwrap(), polynomial);

        // The limit applies to the product of the degrees, even when every
        // individual level fits in one byte.
        let mut tower = vec![3];
        tower.extend([0; 3]);
        tower.push(85);
        tower.extend([0; 255]);
        assert!(Field::define(&[2], &tower).is_ok());
        let mut too_large = vec![2, 0, 0, 128];
        too_large.extend([0; 256]);
        assert!(Field::define(&[2], &too_large).is_err());
    }

    #[cfg(any(all(unix, target_pointer_width = "64"), all(target_arch = "x86_64", target_env = "msvc", target_vendor = "pc")))]
    #[test]
    fn flint_field_survives_creator_thread_exit() {
        let mut field = std::thread::spawn(|| {
            let p = [0xff; 17];
            let mut polynomial = [0; 34];
            polynomial[..17].copy_from_slice(&p);
            polynomial[0] -= 1;
            Field::define(&p, &[&[2u8][..], &polynomial].concat()).unwrap()
        })
        .join()
        .unwrap();

        // x² = -1 uses a heap-backed constant coefficient.
        let mut x = [0; 34];
        x[17] = 1;
        let mut minus_one = [0; 34];
        minus_one[..17].fill(0xff);
        minus_one[0] -= 1;
        assert_eq!(field.apply(FieldOp::Mul, &x, &x).unwrap(), minus_one);
    }
}

#[cfg(test)]
mod benchmarks;
