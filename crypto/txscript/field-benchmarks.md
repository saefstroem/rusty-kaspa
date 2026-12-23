# Kaspa STWO benchmarks

**Pure Rust verified the 70-query proof in 21.75 ms in a single script.** That took 9.3% less time than FLINT and 29.9% less than optimized Rust.

## Proof verification

| Implementation | Single script | 17-transaction replay |
| --- | ---: | ---: |
| Optimized Rust · `d40e0ea1` | 31.05 ms | 33.10 ms |
| FLINT · `7dc8c09f1` | 23.98 ms | 25.46 ms |
| Pure Rust · this change | **21.75 ms** | **23.37 ms** |

The [single-script benchmark](tests/stwo_cairo_verifier/benchmark.rs) times `TxScriptEngine::execute()` with a script-unit limit of `u64::MAX`. All three implementations used one field definition, a 766,455-byte script and an 880,848-byte payload. Each consumed 507,303,849 script units. The harness prepares the proof, script, transaction and engine before starting the timer.

The [ledger replay](tests/stwo_cairo_verifier.rs) times sequential acceptance of the 17 prebuilt transactions through the join. It includes input script execution, UTXO updates, covenant setup, budget calculation and mass checks in the test ledger. All three versions used 15 definitions, 1,655,687 estimated bytes and 6,058,157 compute mass.

## What accounts for the difference?

The [coefficient implementation](src/field/coefficients.rs) uses ordinary unsigned integers. The [tower](src/field.rs) reuses operand and result buffers across opcodes. Products plus one accumulated coefficient fit in `u64` for moduli up to 32 bits and in `u128` for moduli up to 64 bits. Larger moduli use `ruint` through 4,096 bits.

Separate trials used temporary builds with one change at a time. Each row compares the same 70-query script against its own starting build. The effects overlap, so the differences cannot be added together.

| Starting implementation | Change | Before | After | Difference |
| --- | --- | ---: | ---: | ---: |
| Optimized Rust | Replace Montgomery residues with ordinary `u64` residues for small moduli | 31.06 ms | 29.01 ms | −2.05 ms |
| Pure Rust | Allocate fresh left, right and result vectors for every operation | 21.89 ms | 27.01 ms | +5.11 ms |
| Pure Rust | Reduce each product before adding it to the accumulator | 21.89 ms | 24.14 ms | +2.24 ms |
| Pure Rust | Pad CM31 to QM31 for mixed products | 21.89 ms | 21.98 ms | +0.08 ms |
| FLINT | Allocate fresh left, right and result vectors for every operation | 24.00 ms | 29.25 ms | +5.25 ms |
| FLINT | Read four- and eight-byte coefficients directly | 24.00 ms | 22.47 ms | −1.53 ms |
| FLINT | Replace only word arithmetic with native Rust, retaining the original byte decoder | 24.00 ms | 24.19 ms | +0.20 ms |

Buffer reuse had the largest measured effect. The mixed-width change was small compared with run-to-run variation on this proof. The coefficient substitution in optimized Rust changes storage and arithmetic together, so it measures their combined effect.

Direct decoding accounts for much of the gap between this change and FLINT. The original decoder copied each variable-length coefficient into a zero-filled eight-byte array. Reading four bytes as a little-endian `u32` and widening to `u64` helped even with FLINT doing the arithmetic. Replacing FLINT’s word operations alone had little effect with the original decoder.

## Field operations

Pure Rust had lower median latency in 39 of 41 cases versus FLINT and all 41 versus optimized Rust. Goldilocks addition tied FLINT at 35.8 ns, and multiplication took 35.6 ns versus 35.2 ns for FLINT.

Times are nanoseconds per call including decoding and encoding. Definition includes setup and teardown. The percentage compares latency before rounding. Bold marks the faster value when the change is at least 10%.

“CM31 in QM31” uses two CM31 operands under the QM31 definition. “CM31 with QM31” and “M31 with QM31” pair operands of different widths under that same definition.

### FLINT → pure Rust

| Field | Define | Add | Subtract | Multiply |
| --- | ---: | ---: | ---: | ---: |
| M31 | 65 → **39** (−40.2%) | 43 → **36** (−17.2%) | 47 → **40** (−15.0%) | 46 → **36** (−22.1%) |
| CM31 | 102 → **76** (−25.3%) | 52 → **37** (−29.5%) | 57 → **37** (−35.6%) | 63 → **45** (−29.3%) |
| QM31 | 140 → **110** (−20.8%) | 72 → **41** (−43.2%) | 76 → **40** (−47.1%) | 137 → **108** (−21.3%) |
| M31 with QM31 | — | 60 → **40** (−33.9%) | 61 → **40** (−34.2%) | 63 → **39** (−37.4%) |
| CM31 in QM31 | — | 53 → **36** (−31.8%) | 57 → **36** (−36.8%) | 64 → **42** (−34.6%) |
| CM31 with QM31 | — | 65 → **41** (−37.6%) | 65 → **41** (−37.6%) | 81 → **58** (−28.9%) |
| felt252 | 83 → **48** (−42.5%) | 88 → **35** (−59.7%) | 87 → **36** (−59.0%) | 127 → **99** (−22.1%) |
| Baby Bear | 66 → **40** (−39.6%) | 43 → **36** (−16.5%) | 46 → **36** (−22.4%) | 46 → **36** (−22.0%) |
| Baby Bear quartic | 104 → **76** (−26.3%) | 72 → **39** (−46.5%) | 76 → **38** (−49.5%) | 143 → **105** (−27.0%) |
| Goldilocks | 53 → **39** (−26.6%) | 36 → 36 (+0.0%) | 36 → 35 (−1.1%) | 35 → 36 (+1.1%) |
| Goldilocks quadratic | 100 → **87** (−13.1%) | 39 → 36 (−6.5%) | 40 → 36 (−8.6%) | 48 → 46 (−4.6%) |

### Optimized Rust → pure Rust

| Field | Define | Add | Subtract | Multiply |
| --- | ---: | ---: | ---: | ---: |
| M31 | 240 → **39** (−83.8%) | 83 → **36** (−57.0%) | 82 → **40** (−51.6%) | 96 → **36** (−62.5%) |
| CM31 | 308 → **76** (−75.2%) | 114 → **37** (−67.8%) | 114 → **37** (−67.9%) | 124 → **45** (−64.0%) |
| QM31 | 400 → **110** (−72.3%) | 188 → **41** (−78.3%) | 189 → **40** (−78.7%) | 274 → **108** (−60.6%) |
| M31 with QM31 | — | 146 → **40** (−72.6%) | 145 → **40** (−72.3%) | 131 → **39** (−70.0%) |
| CM31 in QM31 | — | 114 → **36** (−68.2%) | 113 → **36** (−68.1%) | 124 → **42** (−66.2%) |
| CM31 with QM31 | — | 160 → **41** (−74.5%) | 160 → **41** (−74.5%) | 242 → **58** (−76.3%) |
| felt252 | 2,078 → **48** (−97.7%) | 157 → **35** (−77.6%) | 159 → **36** (−77.6%) | 189 → **99** (−47.5%) |
| Baby Bear | 238 → **40** (−83.4%) | 83 → **36** (−56.7%) | 82 → **36** (−56.4%) | 95 → **36** (−62.0%) |
| Baby Bear quartic | 344 → **76** (−77.8%) | 185 → **39** (−79.2%) | 185 → **38** (−79.2%) | 293 → **105** (−64.3%) |
| Goldilocks | 153 → **39** (−74.8%) | 76 → **36** (−53.1%) | 76 → **35** (−53.4%) | 89 → **36** (−60.0%) |
| Goldilocks quadratic | 221 → **87** (−60.8%) | 97 → **36** (−62.7%) | 97 → **36** (−62.8%) | 108 → **46** (−57.9%) |

## Reproducing the results

All three implementations ran in release mode on Linux with Rust 1.95.0 and an Intel Core Ultra 9 275HX. The same benchmark sources and proof fixture were used for all builds.

- Proof benchmarks ran on CPU 3. Each trial had three warmups and 54 timed runs. The table reports the median of six trial medians, with each implementation order used once. The temporary builds also used six trials, in forward and reverse order with three different starting orders.
- [Field operations](src/field/benchmarks.rs) ran on CPU 5 with batches of 256 calls. Each trial had one warmup and five samples of at least 100 ms per operation. The table reports the median of three trial medians with rotating implementation order. All 33 arithmetic result hashes matched across all three builds and trials.

For historical builds, copy the two STWO test sources and the field benchmark module from this checkout. Declare `#[cfg(test)] mod benchmarks;` in the optimized Rust branch’s `field.rs`. Run these commands at the workspace root.

```sh
cargo test --release --locked -p kaspa-txscript --test stwo_cairo_verifier sequential_script_verification -- --ignored --nocapture
cargo test --release --locked -p kaspa-txscript --test stwo_cairo_verifier full_proof_verification -- --ignored --nocapture
cargo test --release --locked -p kaspa-txscript --lib stark_field_operations -- --ignored --nocapture
```

<details>
<summary>Earlier comparison of flat FLINT, tower FLINT and the two Rust baselines</summary>

**Tower FLINT verified the 70-query proof in 24.91 ms.** That took 23.9% less time than optimized Rust, 45.0% less than flat FLINT and 37.7% less than Alex’s Rust baseline.

## Full proof verification

| Implementation | Time | Field definitions | Estimated size | Compute mass |
| --- | ---: | ---: | ---: | ---: |
| Alex’s Rust · `84ebade9` | 39.98 ms | 15 | 1,655,687 B | 6,058,157 |
| Flat FLINT · `4ff11164` | 45.31 ms | 3,095 | 1,915,153 B | 6,738,423 |
| Optimized Rust · `d40e0ea1` | 32.71 ms | 15 | 1,655,687 B | 6,058,157 |
| Tower FLINT · `7dc8c09f1` | **24.91 ms** | 15 | 1,655,687 B | 6,058,157 |

One `OpFieldDefine` per verification part covers M31, CM31 and QM31. Operand widths of 4, 8 and 16 bytes select the level, so the script can keep STWO’s native coordinates. Compared with flat FLINT, the 17 transactions use 3,080 fewer definitions, 259,466 fewer bytes and 680,266 less compute mass. This comparison includes changes to the script, field representation and opcode pricing.

## Single-script STWO verification

The same 70-query proof runs as one script with one field definition. The verifier runs the setup and all queries in one engine with a script-unit limit of `u64::MAX`. Both implementations execute the same 766,455-byte script against the same 880,848-byte proof payload and consume 507,303,849 script units. The timer covers `TxScriptEngine::execute()`, including proof payload reads and script checks. The harness builds the script, transaction context and engine before timing. Transaction acceptance and block validation are outside the timed path.

| Implementation | First median | Second median | Mean of medians |
| --- | ---: | ---: | ---: |
| Optimized Rust · `d40e0ea1` | 31.065 ms | 31.021 ms | 31.04 ms |
| Tower FLINT · `7dc8c09f1` | 23.623 ms | 23.568 ms | **23.60 ms** |

Tower FLINT took **24.0% less time**. Both release builds ran on CPU 3 of the same Intel Core Ultra 9 275HX with Rust 1.95.0. Each trial used three warmups and 54 timed runs. The second trial reversed the implementation order.

## Field operations

The earlier tower implementation handles extensions in Rust. FLINT performs modular arithmetic on the coefficients with `nmod` for moduli up to 64 bits and `fmpz_mod` for larger ones. A mixed product scales the wider operand’s coefficients directly.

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
| Tower FLINT · `7dc8c09f1` | 24.860 ms | 24.956 ms |

The [field benchmark](src/field/benchmarks.rs) ran on CPU 5. Each trial used one warmup and five samples of at least 100 ms per operation, in batches of 256 calls. Arithmetic includes operand decoding and result encoding. Definition includes setup and teardown. Inputs came from the same seed. The flat FLINT harness converted QM31 coordinates outside the timed loop. All 33 arithmetic result hashes matched across the implementations that support each case, including 27 shared by all four.

</details>
