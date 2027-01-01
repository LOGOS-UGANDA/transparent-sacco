# Android deposit planning proof experiment

## Scope

This test asks the phone to prove which accounts a fictional UGX 100,000 savings deposit needs. It does not apply the deposit or prove a complete private transaction. LEZ v0.3.1 uses separate plan and apply receipts and a final succinct proof. See `state_machine/src/privacy_preserving_transaction/circuit/mod.rs` lines 204–250 and 348–390 in the LEZ checkout.

## Result on 1 January 2027

**The first verified planning proof took 1,364.912 seconds (22 minutes 44.912 seconds).** The phone generated and verified the receipt locally. Even planning alone took too long for a member to wait at a counter on this setup. Do not use this as an estimate for other devices or as a completed deposit time.

| Attempt | Outcome |
| --- | --- |
| Native circuits 4.1.0 | Witness generation failed. |
| Native circuits 4.0.3, unoptimized | Timed out after 300 seconds. |
| Native circuits 4.0.3, optimized RV32IM | Timed out after 900 seconds. Android reported thermal status 1 during the run. |
| Same optimized executable, longer limit | Verified. The timer recorded 1364.911974584 seconds. |

The successful run used eight segments and 491,520 total cycles. RISC Zero reported 84,296 user cycles, 184,959 paging cycles and 222,265 reserved cycles. Battery temperature rose from 38.3 to 39.1 °C. Android reported thermal status 0 at the recorded checkpoints. These readings cannot rule out changes in CPU speed.

This is one completed run. Three successful repeats, the apply stages and the final privacy proof are still outstanding. Timeouts are excluded from the measurement. No money moved and no transaction was submitted.

## Test configuration

- Samsung SM-G965U, Android 10, ARM64. SACCO ledger revision `1c11751`.
- Guest image ID `9c8b2ed1899470e74d5a6c047f50bfdf5053824c74de61f3747e0105d3b3845a`.
- Guest file SHA-256 `f12d691206d2f020e56d94b01792183a1e62d2db41af9ad2a6c207fc005d3155`.
- Synthetic input SHA-256 `e3aa0082a5865dfc52b1495db8dfd924e83749927b44cb4a70f9d36d5ca983f6`.
- RISC Zero 3.0.5 local CPU prover with development mode disabled at compile time. The monotonic timer includes guest execution and generation of a composite receipt. File loading, setup, transfer and the separate verification call are outside the timer.
- Pin the RV32IM, Keccak and recursion circuit `-sys` packages to 4.0.3. Their Rust circuit versions were 4.0.5, 4.0.6 and 4.0.5 respectively.
- The optimized executable uses Rust opt-level 2 with debug assertions off and RV32IM C++ at -O1. Keccak and recursion C++ remain at -O0. Target Android API 29 with NDK r28c. Executable SHA-256 `bc007a6e524ca59fc4cf75a82b64480cd3db978f7c8cdde5a8aba0699c3078ea`.

## Repeating the measurement

This is a standalone command-line test on a physical phone. No wallet or network is involved. Use only the synthetic inputs below.

1. Build the SACCO guest as described in [the acceptance audit](../phase4-acceptance.md). Use the RISC Zero guest binary, not the desktop client. Check the guest file digest before comparing results.
2. On the build machine, use the [deposit fixture](../../programs/sacco_ledger/tests/support/deposit.rs) as `mod deposit` in a temporary Rust integration test in the ledger workspace. With the workspace versions of `nssa_core` and `sacco_ledger_core`, write the framed input below. The two frames correspond to `Program::write_plan_inputs` in LEZ v0.3.1.

```rust
#[path = "support/deposit.rs"]
mod deposit;

#[test]
fn write_plan_fixture() {
    use nssa_core::{program::{CallKind, PlanInput}, to_borsh_frame};
    let ctx = deposit::context(7);
    let input = PlanInput {
        self_account_id: deposit::PROGRAM,
        caller_account_id: None,
        accounts: deposit::roles(&ctx).to_vec(),
        instruction_data: sacco_ledger_core::codec::encode(&deposit::instruction(&ctx)),
    };
    let mut bytes = to_borsh_frame(&CallKind::Plan);
    bytes.extend(to_borsh_frame(&input));
    std::fs::write("synthetic-plan.bin", bytes).unwrap();
}
```

3. Build a separate ARM64 Android executable with the following dependency and main function. It must have the native CPU proving libraries linked. The SACCO application itself does not ship a phone prover.

```toml
[dependencies]
risc0-zkvm = { version = "=3.0.5", default-features = false, features = ["prove", "disable-dev-mode"] }
```

```rust
use risc0_zkvm::{compute_image_id, ExecutorEnv, LocalProver, Prover, ProverOpts};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let elf = std::fs::read(args.next().ok_or("missing guest")?)?;
    let input = std::fs::read(args.next().ok_or("missing synthetic input")?)?;
    let id = compute_image_id(&elf)?;
    let env = ExecutorEnv::builder()
        .segment_limit_po2(16)
        .write_slice(&input)
        .build()?;
    let prover = LocalProver::new("phone");
    let opts = ProverOpts::default();
    eprintln!("Starting local deposit plan, guest {id}");
    let start = std::time::Instant::now();
    let result = prover.prove_with_opts(env, &elf, &opts)?;
    let elapsed = start.elapsed();
    result.receipt.verify(id)?;
    println!("Verified single guest only, time: {elapsed:?}, stats: {:?}", result.stats);
    Ok(())
}
```

4. Copy only the executable, guest and fixture to a fresh temporary directory on the phone. Verify their hashes after transfer. For a repeatability study, run the command below four times as separate processes. The successful experiment used a 20-second monitoring loop with a 45-minute upper limit. Stop if Android thermal status reaches 2, battery temperature reaches 41 °C or charge drops below 10%. Record failures as failures. Keep the first run separate from repeats. Remove the three files and the temporary directory afterwards.

```sh
TMPDIR="$PWD" RAYON_NUM_THREADS=2 timeout 2700 ./prover-arm64 sacco_ledger.bin synthetic-plan.bin
```
