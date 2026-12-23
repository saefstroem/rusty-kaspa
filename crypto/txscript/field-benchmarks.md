# Kaspa STWO benchmarks · Rust and FLINT

**Tower FLINT verified the 70-query proof in 24.91 ms.** That took 23.9% less time than optimized Rust, 45.0% less than flat FLINT and 37.7% less than Alex’s Rust baseline.

## Full proof verification

| Implementation | Time | Field definitions | Estimated size | Compute mass |
| --- | ---: | ---: | ---: | ---: |
| Alex’s Rust · `84ebade9` | 39.98 ms | 15 | 1,655,687 B | 6,058,157 |
| Flat FLINT · `4ff11164` | 45.31 ms | 3,095 | 1,915,153 B | 6,738,423 |
| Optimized Rust · `d40e0ea1` | 32.71 ms | 15 | 1,655,687 B | 6,058,157 |
| Tower FLINT · this change | **24.91 ms** | 15 | 1,655,687 B | 6,058,157 |

One `OpFieldDefine` per verification part covers M31, CM31 and QM31. Operand widths of 4, 8 and 16 bytes select the level, so the script can keep STWO’s native coordinates. Compared with flat FLINT, the 17 transactions use 3,080 fewer definitions, 259,466 fewer bytes and 680,266 less compute mass. This comparison includes changes to the script, field representation and opcode pricing.

## Field operations

The [tower implementation](src/field.rs) handles extensions in Rust. [FLINT](src/field/flint.rs) performs modular arithmetic on the coefficients with `nmod` for moduli up to 64 bits and `fmpz_mod` for larger ones. A mixed product scales the wider operand’s coefficients directly.

Times are in nanoseconds per call, rounded to the nearest nanosecond. The percentage is the change in latency relative to the first implementation in each cell, calculated before rounding. Bold marks the faster time for changes of at least 10%.

“CM31 in QM31” uses two 8-byte operands under a QM31 definition. “CM31 with QM31” uses an 8-byte and a 16-byte operand. “M31 with QM31” uses a 4-byte and a 16-byte operand. All three reuse the QM31 definition.

### Optimized Rust → tower FLINT

| Field | Define | Add | Subtract | Multiply |
| --- | ---: | ---: | ---: | ---: |
| M31 | 236 → **64** (−72.9%) | 80 → **42** (−47.2%) | 80 → **44** (−44.2%) | 92 → **45** (−50.8%) |
| CM31 | 304 → **99** (−67.4%) | 111 → **51** (−53.8%) | 111 → **55** (−50.4%) | 121 → **61** (−49.1%) |
| QM31 | 393 → **137** (−65.1%) | 182 → **71** (−61.1%) | 182 → **75** (−58.7%) | 264 → **134** (−49.1%) |
| M31 with QM31 | — | 142 → **59** (−58.4%) | 149 → **59** (−60.7%) | 128 → **61** (−52.8%) |
| CM31 in QM31 | — | 110 → **53** (−52.3%) | 110 → **56** (−49.7%) | 120 → **62** (−48.5%) |
| CM31 with QM31 | — | 156 → **67** (−57.1%) | 155 → **64** (−59.0%) | 236 → **79** (−66.5%) |
| felt252 | 1,777 → **80** (−95.5%) | 156 → **84** (−46.0%) | 155 → **84** (−45.8%) | 182 → **123** (−32.5%) |
| Baby Bear | 236 → **64** (−72.8%) | 80 → **42** (−47.5%) | 80 → **44** (−44.5%) | 93 → **45** (−51.3%) |
| Baby Bear quartic | 337 → **100** (−70.2%) | 182 → **70** (−61.3%) | 181 → **73** (−59.5%) | 283 → **152** (−46.4%) |
| Goldilocks | 151 → **52** (−65.7%) | 78 → **34** (−55.8%) | 74 → **34** (−53.5%) | 87 → **34** (−60.6%) |
| Goldilocks quadratic | 217 → **97** (−55.4%) | 94 → **38** (−60.0%) | 94 → **38** (−59.4%) | 105 → **47** (−55.7%) |

### Flat FLINT → tower FLINT

All measured arithmetic operations took less time with tower FLINT. The one slower setup was felt252, up 6.5% from flat FLINT.

Flat FLINT could only use base or full-width operands. The two cases requiring CM31 under a QM31 definition are omitted.

| Field | Define | Add | Subtract | Multiply |
| --- | ---: | ---: | ---: | ---: |
| M31 | 77 → **64** (−16.5%) | 77 → **42** (−45.7%) | 77 → **44** (−42.5%) | 81 → **45** (−44.3%) |
| CM31 | 104 → 99 (−4.5%) | 116 → **51** (−56.1%) | 116 → **55** (−52.8%) | 179 → **61** (−65.7%) |
| QM31 | 152 → 137 (−9.9%) | 193 → **71** (−63.2%) | 192 → **75** (−60.8%) | 329 → **134** (−59.2%) |
| M31 with QM31 | — | 145 → **59** (−59.3%) | 148 → **59** (−60.3%) | 163 → **61** (−62.8%) |
| felt252 | 76 → 80 (+6.5%) | 107 → **84** (−21.4%) | 107 → **84** (−21.5%) | 149 → **123** (−17.3%) |
| Baby Bear | 77 → **64** (−16.3%) | 77 → **42** (−45.2%) | 77 → **44** (−42.1%) | 80 → **45** (−43.8%) |
| Baby Bear quartic | 149 → **100** (−32.7%) | 192 → **70** (−63.4%) | 193 → **73** (−62.1%) | 319 → **152** (−52.4%) |
| Goldilocks | 74 → **52** (−30.5%) | 90 → **34** (−61.7%) | 90 → **34** (−61.9%) | 117 → **34** (−70.9%) |
| Goldilocks quadratic | 130 → **97** (−25.5%) | 151 → **38** (−75.0%) | 151 → **38** (−74.7%) | 415 → **47** (−88.8%) |

### Alex’s Rust baseline → tower FLINT

| Field | Define | Add | Subtract | Multiply |
| --- | ---: | ---: | ---: | ---: |
| M31 | 236 → **64** (−72.9%) | 80 → **42** (−47.5%) | 80 → **44** (−44.1%) | 91 → **45** (−50.5%) |
| CM31 | 306 → **99** (−67.6%) | 111 → **51** (−53.8%) | 110 → **55** (−50.3%) | 152 → **61** (−59.5%) |
| QM31 | 396 → **137** (−65.4%) | 184 → **71** (−61.4%) | 183 → **75** (−58.9%) | 401 → **134** (−66.5%) |
| M31 with QM31 | — | 144 → **59** (−59.2%) | 145 → **59** (−59.4%) | 357 → **61** (−83.1%) |
| CM31 in QM31 | — | 111 → **53** (−52.5%) | 117 → **56** (−52.6%) | 152 → **62** (−59.4%) |
| CM31 with QM31 | — | 157 → **67** (−57.2%) | 158 → **64** (−59.5%) | 372 → **79** (−78.8%) |
| felt252 | 1,771 → **80** (−95.5%) | 170 → **84** (−50.4%) | 169 → **84** (−50.2%) | 216 → **123** (−42.9%) |
| Baby Bear | 236 → **64** (−72.8%) | 85 → **42** (−50.5%) | 80 → **44** (−44.2%) | 92 → **45** (−50.8%) |
| Baby Bear quartic | 337 → **100** (−70.2%) | 182 → **70** (−61.3%) | 182 → **73** (−59.6%) | 281 → **152** (−46.0%) |
| Goldilocks | 151 → **52** (−65.8%) | 74 → **34** (−53.3%) | 74 → **34** (−53.4%) | 85 → **34** (−60.0%) |
| Goldilocks quadratic | 226 → **97** (−57.1%) | 95 → **38** (−60.5%) | 94 → **38** (−59.6%) | 138 → **47** (−66.1%) |

## How the benchmarks ran

All four builds used Rust 1.95.0 in release mode on the same Intel Core Ultra 9 275HX running Linux. Each suite ran twice in opposite implementation order on a pinned logical CPU. The tables give the mean of the two trial medians. Field timings varied by up to 13.1% of that mean between trials, so small differences deserve caution.

The [proof benchmark](tests/stwo_cairo_verifier/benchmark.rs) ran on CPU 3. Each trial replayed 17 prebuilt transactions through the join, with three warmups and 54 timed runs. Each replay started with a fresh funded ledger. Timing covers sequential ledger acceptance. The timer starts after preparing the ledger and transaction batch. Proving, transaction construction and network delays are excluded. Size and compute mass include all 17 transactions.

| Implementation | First median | Second median |
| --- | ---: | ---: |
| Alex’s Rust · `84ebade9` | 40.202 ms | 39.752 ms |
| Flat FLINT · `4ff11164` | 45.602 ms | 45.015 ms |
| Optimized Rust · `d40e0ea1` | 32.636 ms | 32.792 ms |
| Tower FLINT · this change | 24.860 ms | 24.956 ms |

The [field benchmark](src/field/benchmarks.rs) ran on CPU 5. Each trial used one warmup and five samples of at least 100 ms per operation, in batches of 256 calls. Arithmetic includes operand decoding and result encoding. Definition includes setup and teardown. Inputs came from the same seed. The flat FLINT harness converted QM31 coordinates outside the timed loop. All 33 arithmetic result hashes matched across the implementations that support each case, including 27 shared by all four.

To run the two benchmarks on this checkout, use the following commands from the workspace root.

```sh
cargo test --release --locked -p kaspa-txscript --test stwo_cairo_verifier full_proof_verification -- --ignored --nocapture
cargo test --release --locked -p kaspa-txscript --lib stark_field_operations -- --ignored --nocapture
```
