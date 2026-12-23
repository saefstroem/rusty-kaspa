//! Run the benchmark in release mode.
//!
//! ```sh
//! cargo test --release --locked -p kaspa-txscript --lib stark_field_operations -- --ignored --nocapture
//! ```
//!
//! To compare with the original PR, copy this module there, add
//! `#[cfg(test)] mod benchmarks;` to field.rs, and set KASPA_FIELD_BENCH_LAYOUT=tower.
//! Both runs print the same result hashes when given equivalent inputs.

use super::{Field, FieldOp};
use rand::{Rng, SeedableRng, rngs::StdRng};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    hint::black_box,
    time::{Duration, Instant},
};

const M31: u64 = (1 << 31) - 1;
const BABY_BEAR: u64 = 2_013_265_921;
const GOLDILOCKS: u64 = 0xffff_ffff_0000_0001;
const BATCH_SIZE: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Layout {
    Polynomial,
    Tower,
}

#[derive(Clone, Copy)]
enum Extension {
    Polynomial(&'static [u64]),
    Qm31,
}

impl Extension {
    fn polynomial(self) -> &'static [u64] {
        match self {
            Self::Polynomial(coefficients) => coefficients,
            Self::Qm31 => &[5, 0, M31 - 4, 0],
        }
    }

    fn definition(self, p: u64, width: usize, layout: Layout) -> Vec<u8> {
        let coefficients = self.polynomial();
        match (layout, self) {
            (Layout::Polynomial, _) => encode(coefficients, width),
            // Stwo uses i² = -1 and u² = 2 + i.
            (Layout::Tower, Self::Qm31) => [&[2][..], &encode(&[p - 1, 0], width), &[2], &encode(&[2, 1, 0, 0], width)].concat(),
            (Layout::Tower, Self::Polynomial([])) => vec![],
            (Layout::Tower, Self::Polynomial(coefficients)) => {
                // The original PR encodes x^d = r(x). Negate the lower coefficients.
                let rhs: Vec<_> = coefficients.iter().map(|c| (p - c) % p).collect();
                [&[coefficients.len() as u8][..], &encode(&rhs, width)].concat()
            }
        }
    }
}

fn encode(coefficients: &[u64], width: usize) -> Vec<u8> {
    coefficients.iter().flat_map(|c| c.to_le_bytes().into_iter().take(width)).collect()
}

// a + bi + cu + diu with i = u² - 2, in the basis (1, u, u², u³).
fn qm31_polynomial_basis([a, b, c, d]: [u64; 4]) -> [u64; 4] {
    [(a + 2 * M31 - 2 * b) % M31, (c + 2 * M31 - 2 * d) % M31, b, d]
}

fn measure(mut batch: impl FnMut()) -> [f64; 5] {
    let mut sample = || {
        let start = Instant::now();
        let mut calls = 0;
        let elapsed = loop {
            batch();
            calls += BATCH_SIZE;
            let elapsed = start.elapsed();
            if elapsed >= Duration::from_millis(100) {
                break elapsed;
            }
        };
        elapsed.as_secs_f64() * 1e9 / calls as f64
    };
    sample(); // Warm up buffers and caches before timing.
    let mut samples = std::array::from_fn(|_| sample());
    samples.sort_by(f64::total_cmp);
    samples
}

fn report(field: &str, operation: &str, batch: impl FnMut(), result_hash: Option<u64>) {
    let [min, _, median, _, max] = measure(batch);
    let hash = result_hash.map_or_else(|| "-".to_owned(), |hash| format!("{hash:016x}"));
    println!("{field:<21} {operation:<6} {median:8.1} {min:8.1} {max:8.1} {hash}");
}

fn report_arithmetic(
    name: &str,
    pairs: &[(Vec<u8>, Vec<u8>)],
    define: impl Fn() -> Field,
    normalize_result: impl Fn(Vec<u8>) -> Vec<u8>,
) {
    for (operation, op) in [("add", FieldOp::Add), ("sub", FieldOp::Sub), ("mul", FieldOp::Mul)] {
        let field = &mut define();
        let mut hash = DefaultHasher::new();
        for (a, b) in pairs {
            normalize_result(field.apply(op, a, b).unwrap()).hash(&mut hash);
        }
        report(
            name,
            operation,
            || {
                for (a, b) in pairs {
                    drop(black_box(field.apply(black_box(op), black_box(a), black_box(b)).unwrap()));
                }
            },
            Some(hash.finish()),
        );
    }
}

fn benchmark_felt252(rng: &mut StdRng) {
    // Starknet's prime 2^251 + 17 * 2^192 + 1, used by Stwo's Poseidon252 channel.
    let modulus = encode(&[1, 0, 0, (1 << 59) + 17], 8);
    let define = || Field::define(black_box(&modulus), black_box(&[])).unwrap();
    report("felt252", "define", || (0..BATCH_SIZE).for_each(|_| drop(black_box(define()))), None);

    let mut sample = || {
        let mut bytes = [0u8; 32];
        loop {
            rng.fill(&mut bytes);
            bytes[31] &= 0x0f;
            if bytes.iter().rev().lt(modulus.iter().rev()) {
                return bytes.to_vec();
            }
        }
    };
    let pairs: Vec<_> = (0..BATCH_SIZE).map(|_| (sample(), sample())).collect();
    report_arithmetic("felt252", &pairs, define, std::convert::identity);
}

#[test]
#[ignore = "microbenchmark: run with --release --ignored --nocapture"]
fn stark_field_operations() {
    use Extension::{Polynomial, Qm31};

    let layout = match std::env::var("KASPA_FIELD_BENCH_LAYOUT").as_deref() {
        Err(std::env::VarError::NotPresent) | Ok("polynomial") => Layout::Polynomial,
        Ok("tower") => Layout::Tower,
        other => panic!("unknown benchmark layout {other:?}"),
    };
    let fields = [
        ("M31", M31, Polynomial(&[])),
        ("CM31", M31, Polynomial(&[1, 0])),
        ("QM31", M31, Qm31),
        ("Baby Bear", BABY_BEAR, Polynomial(&[])),
        ("Baby Bear quartic", BABY_BEAR, Polynomial(&[11, 0, 0, 0])),
        ("Goldilocks", GOLDILOCKS, Polynomial(&[])),
        ("Goldilocks quadratic", GOLDILOCKS, Polynomial(&[2, GOLDILOCKS - 1])),
    ];
    println!("{:<21} {:<6} {:>8} {:>8} {:>8} result hash", "field", "op", "ns/op", "min", "max");
    let mut rng = StdRng::seed_from_u64(1205);
    for (name, p, extension) in fields {
        let width = (p.ilog2() as usize + 1).div_ceil(8);
        let modulus = encode(&[p], width);
        let definition = extension.definition(p, width, layout);
        let define = || {
            // Both Field::define calls consume pre-encoded definitions.
            Field::define(black_box(&modulus), black_box(&definition)).unwrap()
        };
        report(name, "define", || (0..BATCH_SIZE).for_each(|_| drop(black_box(define()))), None);

        let degree = extension.polynomial().len().max(1);
        let mut generate = |count| {
            let coefficients: Vec<_> = (0..count).map(|_| rng.gen_range(0..p)).collect();
            if matches!(extension, Qm31) && count == 4 && layout == Layout::Polynomial {
                encode(&qm31_polynomial_basis(coefficients.try_into().unwrap()), width)
            } else {
                encode(&coefficients, width)
            }
        };
        let pairs: Vec<_> = (0..BATCH_SIZE).map(|_| (generate(degree), generate(degree))).collect();
        let mut workloads = vec![(name, pairs)];
        if matches!(extension, Qm31) {
            workloads.push(("M31 with QM31", (0..BATCH_SIZE).map(|_| (generate(1), generate(degree))).collect()));
        }
        for (label, pairs) in workloads {
            report_arithmetic(label, &pairs, define, |result| {
                if matches!(extension, Qm31) && layout == Layout::Tower {
                    let coefficients =
                        std::array::from_fn(|i| u32::from_le_bytes(result[4 * i..4 * (i + 1)].try_into().unwrap()) as u64);
                    encode(&qm31_polynomial_basis(coefficients), width)
                } else {
                    result
                }
            });
        }
    }
    benchmark_felt252(&mut rng);
}
