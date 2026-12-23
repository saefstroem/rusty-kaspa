//! Run the benchmark in release mode.
//!
//! ```sh
//! cargo test --release --locked -p kaspa-txscript --lib stark_field_operations -- --ignored --nocapture
//! ```
//!
//! To compare with the original tower implementation, copy this module there
//! and add `#[cfg(test)] mod benchmarks;` to field.rs. Both runs use identical
//! inputs and print a hash of each batch's results outside the timed loop.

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

fn encode(coefficients: &[u64], width: usize) -> Vec<u8> {
    coefficients.iter().flat_map(|c| c.to_le_bytes().into_iter().take(width)).collect()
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

fn report_definition(name: &str, modulus: &[u8], levels: &[u8]) -> Field {
    let define = || Field::define(black_box(modulus), black_box(levels)).unwrap();
    report(name, "define", || (0..BATCH_SIZE).for_each(|_| drop(black_box(define()))), None);
    define()
}

fn report_arithmetic(name: &str, field: &mut Field, pairs: &[(Vec<u8>, Vec<u8>)]) {
    for (operation, op) in [("add", FieldOp::Add), ("sub", FieldOp::Sub), ("mul", FieldOp::Mul)] {
        let mut hash = DefaultHasher::new();
        for (a, b) in pairs {
            field.apply(op, a, b).unwrap().hash(&mut hash);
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

fn benchmark_operands(rng: &mut StdRng, name: &str, field: &mut Field, p: u64, lhs: usize, rhs: usize) {
    let width = (p.ilog2() as usize + 1).div_ceil(8);
    let mut sample = |count| {
        let coefficients: Vec<_> = (0..count).map(|_| rng.gen_range(0..p)).collect();
        encode(&coefficients, width)
    };
    let pairs: Vec<_> = (0..BATCH_SIZE).map(|_| (sample(lhs), sample(rhs))).collect();
    report_arithmetic(name, field, &pairs);
}

// Each level gives the right-hand side of x^k = r(x) in base-field coefficients.
fn benchmark_field(rng: &mut StdRng, name: &str, p: u64, levels: &[&[u64]]) -> Field {
    let width = (p.ilog2() as usize + 1).div_ceil(8);
    let mut definition = Vec::new();
    let mut degree = 1;
    for coefficients in levels {
        definition.push((coefficients.len() / degree) as u8);
        definition.extend(encode(coefficients, width));
        degree = coefficients.len();
    }
    let mut field = report_definition(name, &encode(&[p], width), &definition);
    benchmark_operands(rng, name, &mut field, p, degree, degree);
    field
}

fn benchmark_felt252(rng: &mut StdRng) {
    // Starknet's prime 2^251 + 17 * 2^192 + 1, used by Stwo's Poseidon252 channel.
    let modulus = encode(&[1, 0, 0, (1 << 59) + 17], 8);
    let mut field = report_definition("felt252", &modulus, &[]);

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
    report_arithmetic("felt252", &mut field, &pairs);
}

#[test]
#[ignore = "microbenchmark: run with --release --ignored --nocapture"]
fn stark_field_operations() {
    println!("{:<21} {:<6} {:>8} {:>8} {:>8} result hash", "field", "op", "ns/op", "min", "max");
    let mut rng = StdRng::seed_from_u64(1205);

    // Stwo uses i² = -1 and u² = 2 + i.
    let i_squared = &[M31 - 1, 0];
    let u_squared = &[2, 1, 0, 0];
    benchmark_field(&mut rng, "M31", M31, &[]);
    benchmark_field(&mut rng, "CM31", M31, &[i_squared]);
    let mut qm31 = benchmark_field(&mut rng, "QM31", M31, &[i_squared, u_squared]);
    benchmark_operands(&mut rng, "M31 with QM31", &mut qm31, M31, 1, 4);

    benchmark_field(&mut rng, "Baby Bear", BABY_BEAR, &[]);
    benchmark_field(&mut rng, "Baby Bear quartic", BABY_BEAR, &[&[BABY_BEAR - 11, 0, 0, 0]]);
    benchmark_field(&mut rng, "Goldilocks", GOLDILOCKS, &[]);
    benchmark_field(&mut rng, "Goldilocks quadratic", GOLDILOCKS, &[&[GOLDILOCKS - 2, 1]]);
    benchmark_felt252(&mut rng);

    // Reuse the same tower for its intermediate field and mixed-level products.
    // Append new cases to preserve the original seeded benchmark inputs.
    benchmark_operands(&mut rng, "CM31 in QM31", &mut qm31, M31, 2, 2);
    benchmark_operands(&mut rng, "CM31 with QM31", &mut qm31, M31, 2, 4);
}
