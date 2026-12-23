//! Push a modulus p and then a polynomial before executing FIELD_DEFINE.
//! Integers are little-endian. Each coefficient occupies as many bytes as
//! the minimally encoded p, constant term first. The leading 1 is implicit.
//!
//! For example, p = 7 and `[1, 0]` define x² + 1. In this field `[3, 4]`
//! means 3 + 4x, and `[0, 1]` squared gives `[6, 0]`. An empty polynomial
//! selects scalar arithmetic modulo p. FIELD_ADD, FIELD_SUB and FIELD_MUL
//! accept scalars or full elements and return the wider operand's width.
//!
//! The script chooses p and the polynomial. The same operations work in
//! quotient rings when p is composite or the polynomial is reducible.

use crate::TxScriptError;

cfg_if::cfg_if! {
    if #[cfg(any(all(unix, target_pointer_width = "64"), all(target_arch = "x86_64", target_env = "msvc", target_vendor = "pc")))] {
        mod flint;
        use flint::Arithmetic;

        #[cfg(test)]
        mod portable;
    } else {
        mod portable;
        use portable::Arithmetic;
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

pub struct Field {
    modulus: Vec<u8>,
    element_width: usize,
    arithmetic: Box<Arithmetic>,
}

fn invalid(reason: &str) -> TxScriptError {
    TxScriptError::InvalidState(reason.to_owned())
}

fn check_coefficients(p: &[u8], bytes: &[u8]) -> Result<(), TxScriptError> {
    for coefficient in bytes.chunks_exact(p.len()) {
        if coefficient.iter().rev().ge(p.iter().rev()) {
            return Err(invalid("field coefficient must be smaller than the modulus"));
        }
    }
    Ok(())
}

impl Field {
    pub fn define(p: &[u8], polynomial: &[u8]) -> Result<Self, TxScriptError> {
        if p.is_empty() || p.len() > MAX_MODULUS_BYTES || p.last() == Some(&0) || p == [1] {
            return Err(invalid("expected a minimally encoded modulus between 2 and 2^4096 - 1"));
        }
        let degree = polynomial.len() / p.len();
        if !polynomial.len().is_multiple_of(p.len()) || degree == 1 || degree > MAX_DEGREE {
            return Err(invalid("expected an empty polynomial or 2 to 255 coefficients"));
        }
        check_coefficients(p, polynomial)?;
        Ok(Self {
            modulus: p.to_vec(),
            element_width: polynomial.len().max(p.len()),
            arithmetic: Box::new(Arithmetic::new(p, polynomial)),
        })
    }

    pub fn apply(&mut self, op: FieldOp, a: &[u8], b: &[u8]) -> Result<Vec<u8>, TxScriptError> {
        for operand in [a, b] {
            if operand.len() != self.modulus.len() && operand.len() != self.element_width {
                return Err(invalid("expected a scalar or a full field element"));
            }
            check_coefficients(&self.modulus, operand)?;
        }
        Ok(self.arithmetic.apply(op, a, b))
    }

    // Provisional prices for modulus setup and reading each polynomial coefficient.
    pub fn define_units(p: &[u8], polynomial_len: usize) -> u64 {
        let limbs = p.len().div_ceil(8) as u64;
        let coefficients = polynomial_len.div_ceil(p.len().max(1)) as u64;
        6_000 * limbs * limbs + coefficients * (500 + 25 * limbs * limbs)
    }

    // Charge by the number of 64-bit words in the larger operand.
    pub fn units(&self, op: FieldOp, operand_width: usize) -> u64 {
        let coefficients = operand_width.div_ceil(self.modulus.len());
        let words = (coefficients * self.modulus.len().div_ceil(8)) as u64;
        match op {
            FieldOp::Add | FieldOp::Sub => 1_000 + 600 * words,
            FieldOp::Mul => 1_000 + 700 * words + 150 * words * words,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use num_bigint::BigUint;
    use rand::{Rng, SeedableRng, rngs::StdRng};

    const P: u32 = (1 << 31) - 1;

    fn enc(limbs: &[u32]) -> Vec<u8> {
        limbs.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    #[test]
    fn matches_stwo_field_arithmetic() {
        // Stwo encodes a + bi + cu + diu. Substituting i = u² - 2 gives the
        // power basis of the monic polynomial (u² - 2)² + 1.
        fn decode(value: &serde_json::Value) -> Vec<u8> {
            let bytes = crate::hex::decode(value.as_str().unwrap()).unwrap();
            if bytes.len() != 16 {
                return bytes;
            }
            let [a, b, c, d] = std::array::from_fn(|i| u32::from_le_bytes(bytes[4 * i..4 * i + 4].try_into().unwrap()));
            let sub_twice = |x: u32, y: u32| (i64::from(x) - 2 * i64::from(y)).rem_euclid(i64::from(P)) as u32;
            enc(&[sub_twice(a, b), sub_twice(c, d), b, d])
        }

        let p = P.to_le_bytes();
        let mut cm31 = Field::define(&p, &enc(&[1, 0])).unwrap();
        let mut qm31 = Field::define(&p, &enc(&[5, 0, P - 4, 0])).unwrap();
        let vectors: serde_json::Value = serde_json::from_str(include_str!("../test-data/stwo/qm31_vectors.json")).unwrap();
        for v in vectors.as_array().unwrap() {
            let (a, b) = (decode(&v["a"]), decode(&v["b"]));
            let f = if a.len() == 16 { &mut qm31 } else { &mut cm31 };
            assert_eq!(f.apply(FieldOp::Add, &a, &b).unwrap(), decode(&v["add"]), "add {v}");
            assert_eq!(f.apply(FieldOp::Sub, &a, &b).unwrap(), decode(&v["sub"]), "sub {v}");
            assert_eq!(f.apply(FieldOp::Mul, &a, &b).unwrap(), decode(&v["mul"]), "mul {v}");
            if !v["inv"].is_null() {
                assert_eq!(
                    f.apply(FieldOp::Mul, &a, &decode(&v["inv"])).unwrap(),
                    [enc(&[1]), vec![0; a.len() - 4]].concat(),
                    "inv {v}"
                );
            }
        }
        assert_eq!(vectors.as_array().unwrap().len(), 480);
    }

    #[test]
    fn scalar_and_polynomial_operands_can_alternate() {
        let mut field = Field::define(&[7], &[1, 0]).unwrap();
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

    #[test]
    fn random_polynomials_obey_ring_laws() {
        let two = BigUint::from(2u8);
        let moduli: Vec<_> = [2u64, 3, 15, 251, 65537, (1 << 31) - 1, 15 * (1 << 27) + 1, 0xffff_ffff_0000_0001, u64::MAX - 58]
            .into_iter()
            .map(BigUint::from)
            .chain([two.pow(64) + 1u8, two.pow(127) - 1u8, two.pow(255) - 19u8, two.pow(100) + 277u32, two.pow(521) - 1u8])
            .collect();
        let mut rng = StdRng::seed_from_u64(42);
        for p in &moduli {
            for d in [1, 2, 3, 4, 6, 9, 12] {
                let polynomial = if d == 1 { vec![] } else { random_element(&mut rng, p, d) };
                let mut field = Field::define(&p.to_bytes_le(), &polynomial).unwrap();
                let mut op = |op, a: &[u8], b: &[u8]| field.apply(op, a, b).unwrap();
                let lift = |c0: BigUint| {
                    let mut coefficients = vec![BigUint::ZERO; d];
                    coefficients[0] = c0;
                    encode(p, &coefficients)
                };
                let one = lift(BigUint::from(1u8));
                let (add, sub, mul) = (FieldOp::Add, FieldOp::Sub, FieldOp::Mul);
                for _ in 0..2 {
                    let (a, b, c) = (random_element(&mut rng, p, d), random_element(&mut rng, p, d), random_element(&mut rng, p, d));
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
                    assert_eq!(op(mul, &a, &one), a, "p {p}, degree {d}");
                    let scalar = random_element(&mut rng, p, 1);
                    let padded = lift(BigUint::from_bytes_le(&scalar));
                    assert_eq!(op(mul, &scalar, &a), op(mul, &padded, &a), "p {p}, degree {d}");
                    assert_eq!(op(sub, &a, &scalar), op(sub, &a, &padded), "p {p}, degree {d}");
                }
            }
        }
    }

    #[test]
    fn matches_arkworks_bn254_extensions() {
        use ark_bn254::{Fq, Fq2, Fq6, Fq12};
        use ark_ff::{BigInteger, PrimeField, UniformRand, Zero};

        let p = Fq::MODULUS.to_bytes_le();
        let fq = |x: &Fq| {
            let mut b = x.into_bigint().to_bytes_le();
            b.resize(32, 0);
            b
        };
        let fq2 = |x: &Fq2| [fq(&x.c0), fq(&x.c1)].concat();
        // Arkworks uses i² = -1, v³ = 9 + i and w² = v. Substituting
        // i = v³ - 9 or i = w⁶ - 9 puts both fields in a power basis.
        let power_basis = |terms: &[Fq2]| {
            let real = terms.iter().map(|term| term.c0 - Fq::from(9u8) * term.c1);
            let high = terms.iter().map(|term| term.c1);
            real.chain(high).flat_map(|x| fq(&x)).collect::<Vec<_>>()
        };
        let fq6 = |x: &Fq6| power_basis(&[x.c0, x.c1, x.c2]);
        let fq12 = |x: &Fq12| power_basis(&[x.c0.c0, x.c1.c0, x.c0.c1, x.c1.c1, x.c0.c2, x.c1.c2]);
        let define = |degree: usize| {
            // (x^(d/2) - 9)² + 1 = x^d - 18x^(d/2) + 82.
            let mut polynomial = vec![Fq::zero(); degree];
            polynomial[0] = Fq::from(82u8);
            polynomial[degree / 2] = -Fq::from(18u8);
            Field::define(&p, &polynomial.iter().flat_map(fq).collect::<Vec<_>>()).unwrap()
        };
        let mut quadratic = Field::define(&p, &fq2(&Fq2::from(1u64))).unwrap();
        let mut sextic = define(6);
        let mut degree_twelve = define(12);
        let mut rng = StdRng::seed_from_u64(7);
        for _ in 0..20 {
            let (a, b, s) = (Fq12::rand(&mut rng), Fq12::rand(&mut rng), Fq::rand(&mut rng));
            assert_eq!(degree_twelve.apply(FieldOp::Add, &fq12(&a), &fq12(&b)).unwrap(), fq12(&(a + b)));
            assert_eq!(degree_twelve.apply(FieldOp::Sub, &fq12(&a), &fq12(&b)).unwrap(), fq12(&(a - b)));
            assert_eq!(degree_twelve.apply(FieldOp::Mul, &fq12(&a), &fq12(&b)).unwrap(), fq12(&(a * b)));
            assert_eq!(sextic.apply(FieldOp::Mul, &fq6(&a.c0), &fq6(&b.c1)).unwrap(), fq6(&(a.c0 * b.c1)));
            assert_eq!(quadratic.apply(FieldOp::Mul, &fq2(&a.c0.c2), &fq2(&b.c1.c1)).unwrap(), fq2(&(a.c0.c2 * b.c1.c1)));
            let lifted = Fq12::new(Fq6::new(Fq2::new(s, Fq::zero()), Fq2::zero(), Fq2::zero()), Fq6::zero());
            assert_eq!(degree_twelve.apply(FieldOp::Mul, &fq(&s), &fq12(&a)).unwrap(), fq12(&(lifted * a)));
        }
    }

    #[test]
    fn matches_risc0_baby_bear_extension() {
        use risc0_core::field::baby_bear::{Elem, ExtElem, P as BP};
        let enc = |x: &ExtElem| x.elems().iter().flat_map(|e| e.as_u32().to_le_bytes()).collect::<Vec<u8>>();
        let mut f = Field::define(&BP.to_le_bytes(), &self::enc(&[11, 0, 0, 0])).unwrap();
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
            [2u64, 3, P as u64, 15 * (1 << 27) + 1, 0xffff_ffff_0000_0001].into_iter().map(BigUint::from).collect();
        moduli.extend([two.pow(255) - 19u8, BigUint::parse_bytes(BLS12_381_P, 16).unwrap()]);
        for bits in [8, 64, 128, 192, 256, 320, 384, 448, 512, 576, 640, 768, 896, 1024, 1280, 1536, 1792, 2048, 3072, 3584] {
            moduli.extend([two.pow(bits) - 1u8, two.pow(bits) + 1u8]);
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
            // Keep the wider moduli practical to test in debug builds.
            let (degrees, rounds) = if p.bits() <= 512 { (&[2, 3, 4, 6, 12][..], 60) } else { (&[2, 12][..], 12) };
            for &degree in degrees {
                let polynomial = random_element(&mut rng, p, degree);
                let mut field = Field::define(&modulus, &polynomial).unwrap();
                let mut reference = portable::Arithmetic::new(&modulus, &polynomial);
                for i in 0..rounds {
                    for (left, right) in [(degree, degree), (1, degree), (degree, 1), (1, 1)] {
                        let mut sample = |k: usize, count: usize| {
                            if i < 9 { encode(p, &vec![edges[k % 3].clone(); count]) } else { random_element(&mut rng, p, count) }
                        };
                        let (a, b) = (sample(i / 3, left), sample(i, right));
                        for op in [FieldOp::Add, FieldOp::Sub, FieldOp::Mul] {
                            assert_eq!(
                                field.apply(op, &a, &b).unwrap(),
                                reference.apply(op, &a, &b),
                                "p {p}, degree {degree}, {op:?}"
                            );
                        }
                    }
                }
                for not_canonical in [&modulus[..], &vec![0xff; modulus.len()]] {
                    assert!(field.apply(FieldOp::Add, not_canonical, &encode(p, std::slice::from_ref(&one))).is_err(), "p {p}");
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
        assert!(Field::define(&[7], &[0; MAX_DEGREE + 1]).is_err());
        assert!(Field::define(&[7], &[1]).is_err());
        assert!(Field::define(&[7], &[1, 7]).is_err());
        assert!(Field::define(&[1, 1], &[1, 0, 0]).is_err());

        let mut field = Field::define(&[1, 1], &[1, 0, 0, 0]).unwrap();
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
        // The modulus, then the prices of an addition, of a multiplication and of a scalar field definition.
        let cases = [
            (BigUint::from(3u8), 1_600, 1_850, 6_000),
            (two.pow(31) - 1u8, 1_600, 1_850, 6_000),
            (two.pow(64) - 1u8, 1_600, 1_850, 6_000),
            (two.pow(64) + 1u8, 2_200, 3_000, 24_000),
            (two.pow(255) - 19u8, 3_400, 6_200, 96_000),
            (BigUint::parse_bytes(BLS12_381_P, 16).unwrap(), 4_600, 10_600, 216_000),
            (two.pow(385) + 1u8, 5_200, 13_250, 294_000),
            (two.pow(4096) - 1u8, 39_400, 660_200, 24_576_000),
        ];
        for (p, add, mul, define) in cases {
            let bytes = p.to_bytes_le();
            let field = Field::define(&bytes, &[]).unwrap();
            assert_eq!(field.units(FieldOp::Add, bytes.len()), add, "p {p}");
            assert_eq!(field.units(FieldOp::Sub, bytes.len()), add, "p {p}");
            assert_eq!(field.units(FieldOp::Mul, bytes.len()), mul, "p {p}");
            assert_eq!(Field::define_units(&bytes, 0), define, "p {p}");
        }
        // CM31 and QM31 elements contain two and four base-field coefficients.
        let p = P.to_le_bytes();
        let cm31 = Field::define(&p, &enc(&[1, 0])).unwrap();
        let qm31 = Field::define(&p, &enc(&[5, 0, P - 4, 0])).unwrap();
        assert_eq!(cm31.units(FieldOp::Add, 8), 2_200);
        assert_eq!(cm31.units(FieldOp::Mul, 8), 3_000);
        assert_eq!(qm31.units(FieldOp::Sub, 16), 3_400);
        assert_eq!(qm31.units(FieldOp::Mul, 16), 6_200);
        assert_eq!(Field::define_units(&p, 16), 8_100);
    }

    #[test]
    fn goldilocks_extension_matches_winterfell_formula() {
        const G: u64 = 0xffff_ffff_0000_0001;
        let mul = |a: u64, b: u64| (a as u128 * b as u128 % G as u128) as u64;
        let add = |a: u64, b: u64| ((a as u128 + b as u128) % G as u128) as u64;
        let enc = |a: [u64; 2]| [a[0].to_le_bytes(), a[1].to_le_bytes()].concat();
        let mut f = Field::define(&G.to_le_bytes(), &enc([2, G - 1])).unwrap();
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
        let mut field = Field::define(&[2], &polynomial).unwrap();
        let mut x = [0; MAX_DEGREE];
        x[1] = 1;
        let mut highest = [0; MAX_DEGREE];
        highest[MAX_DEGREE - 1] = 1;
        assert_eq!(field.apply(FieldOp::Mul, &highest, &x).unwrap(), polynomial);
    }

    #[cfg(any(all(unix, target_pointer_width = "64"), all(target_arch = "x86_64", target_env = "msvc", target_vendor = "pc")))]
    #[test]
    fn flint_field_survives_creator_thread_exit() {
        let mut field = std::thread::spawn(|| {
            let p = [0xff; 17];
            let mut polynomial = [0; 34];
            polynomial[..17].copy_from_slice(&p);
            polynomial[0] -= 1;
            Field::define(&p, &polynomial).unwrap()
        })
        .join()
        .unwrap();

        // x² - 1 has a heap-backed constant coefficient.
        let mut x = [0; 34];
        x[17] = 1;
        let mut one = [0; 34];
        one[0] = 1;
        assert_eq!(field.apply(FieldOp::Mul, &x, &x).unwrap(), one);
    }
}

#[cfg(test)]
mod benchmarks;
