# Approval decisions in Rattle

An experiment, not part of the build. It rewrites the decision part of `code-rs/core/src/safety.rs` in [Rattle](https://github.com/anthropics/rattle), a Rust-like language whose compiler checks proofs, to see what that costs and what it gives.

`src/lib.rt` covers `assess_patch_safety` and `assess_safety_for_untrusted_command`. The build fails unless these hold for every input:

- A read-only sandbox never lets a patch through without asking.
- Nothing is approved to run without a sandbox, except under `DangerFullAccess`. (Commands that are known to be safe or already approved are decided before this code.)
- An empty patch is rejected.
- `UnlessTrusted` always asks about a command, and `Never` never does.

## What it doesn't cover

- Path handling. Whether a patch stays inside the writable roots is an input.
- What callers do with a decision.
- The Rust code itself. The proofs are about the Rattle copy, and `compare.rs` checks that both give the same answers.

## Running it

Rattle has no releases, so build its compiler first: clone it beside this repository and follow its README (2 h 35 min on 12 threads of a Ryzen 9 5950X, 32 GiB of memory). It needs x86-64 Linux. Then, in this folder:

```sh
bazel build //:safety                      # check the proofs
bazel run //table | diff - decisions.txt   # print all 216 decisions
```
