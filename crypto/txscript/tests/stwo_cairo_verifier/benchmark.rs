//! Run with `cargo test --release --locked -p kaspa-txscript --test stwo_cairo_verifier full_proof_verification -- --ignored --nocapture`.

use super::*;
use kaspa_consensus_core::tx::PopulatedTransaction;
use kaspa_txscript::parse_script;
use std::time::Instant;

// Parsing skips pushed data, which can also contain the byte for OpFieldDefine.
// Every definition in the generated scripts executes unconditionally.
fn field_definitions(script: &[u8]) -> usize {
    let mut depth = 0;
    let mut count = 0;
    for op in parse_script::<PopulatedTransaction, SigHashReusedValuesUnsync>(script) {
        let code = op.unwrap().value();
        if code == OpIf || code == OpNotIf {
            depth += 1;
        } else if code == OpEndIf {
            depth -= 1;
        } else if code == OpFieldDefine {
            assert_eq!(depth, 0, "conditional field definition");
            count += 1;
        }
    }
    count
}

#[test]
#[ignore = "full STWO verification benchmark"]
fn full_proof_verification() {
    let proof = load_proof();
    let parts = build(&proof, false);
    let n = parts.n_parts();
    let definitions: usize = (0..n).map(|k| field_definitions(&parts.part(k).redeem)).sum();

    // Accept each transaction once to finalize its compute budget and ID before
    // constructing its children. Save the funded ledger for fresh replays.
    let mut funded = Ledger::default();
    let funding = funded.fund(1, n as u64 * VALUE + FEE);
    let mut ledger = funded.clone();
    let redeems: Vec<_> = (0..n).map(|k| parts.part(k).redeem.as_slice()).collect();
    let (start, mass) = ledger.accept(start_tx(&redeems, funding), &[]).unwrap();
    let mut transactions = vec![start];
    let (mut bytes, mut compute) = (mass.bytes, mass.compute);
    let mut joins = Vec::with_capacity(n);
    for k in 0..n {
        let part = parts.part(k);
        let tx = part_tx(&transactions[0], k, &part.redeem, &part.payload, &[&parts.join]);
        let (tx, mass) = ledger.accept(tx, &[]).unwrap();
        joins.push(spend(TransactionOutpoint::new(tx.id(), 0), &parts.join));
        transactions.push(tx);
        bytes += mass.bytes;
        compute += mass.compute;
    }
    let covenant = transactions[0].outputs[0].covenant.unwrap().covenant_id;
    let receipt = bound(n as u64 * (VALUE - FEE) - FEE, &parts.accepted, covenant);
    let (join, mass) = ledger.accept(new_tx(joins, vec![receipt], vec![]), &[]).unwrap();
    let accepted = TransactionOutpoint::new(join.id(), 0);
    transactions.push(join);
    bytes += mass.bytes;
    compute += mass.compute;

    let replay = || {
        let mut ledger = funded.clone();
        let batch = transactions.clone();
        let start = Instant::now();
        for tx in batch {
            ledger.accept(tx, &[]).unwrap();
        }
        let elapsed = start.elapsed();
        assert!(ledger.utxos.contains_key(&accepted));
        elapsed
    };
    for _ in 0..3 {
        replay();
    }
    let mut times: [_; 54] = std::array::from_fn(|_| replay());
    times.sort_unstable();
    let mid = times.len() / 2;
    let median = (times[mid - 1] + times[mid]) / 2;
    println!(
        "{} queries, {} transactions, {definitions} field definitions, {bytes} bytes, compute mass {compute}, median {:.3} ms over {} runs",
        proof.c("n_queries"),
        transactions.len(),
        median.as_secs_f64() * 1_000.0,
        times.len()
    );
}
