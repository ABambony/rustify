---
name: rust-guidelines
description: Microsoft Pragmatic Rust Guidelines (M-* rules on correctness, panics, unsafe, errors, API/library UX, performance, docs, logging, project layout, macros, AI-friendly design). ALWAYS apply when writing, editing, reviewing, or refactoring Rust code — any .rs or Cargo.toml file in apps/*-rs (scheduler-rs, timers-rs, parser-rs, ...) or libs/*/rust (twir-* crates), the root Cargo.toml workspace, or Rust code review. Triggers on Rust work, new crates/modules/types/traits, error handling design, async/tokio hot paths, clippy/lint questions.
metadata:
  author: Microsoft Corporation
  license: MIT
  source: https://microsoft.github.io/rust-guidelines/agents/all.txt
  fetched: "2026-10-22"
---

# Pragmatic Rust Guidelines (Microsoft)

Source: <https://microsoft.github.io/rust-guidelines/agents/index.html> (agent dump:
<https://microsoft.github.io/rust-guidelines/agents/all.txt>, repo:
<https://github.com/microsoft/rust-guidelines>). Fetched 2026-10-22.

Copyright (c) Microsoft Corporation. Licensed under the MIT license; the full license text
is in [`references/LICENSE.md`](references/LICENSE.md). The `references/*.md` files are the
upstream text split by chapter, unmodified apart from a two-line source/license header.
This file is an index and a summary; when a rule matters for the change at hand, read its
full text (rationale, examples, exceptions) in the reference file listed below.

## Project-specific overrides (these win)

Where these guidelines conflict with the repo's own rules, the repo wins:

- **Root `AGENTS.md` §3 (database):** SQL lives only in `twir-repositories`
  (`libs/repositories/rust/<repo>/postgres.rs`); only `twir-repositories` and `twir-baseapp`
  may depend on `sqlx`; production queries use the sqlx checked macros (`query!`,
  `query_as!`, `query_scalar!`, `query_file_as!`), never runtime `sqlx::query(...)` or
  string-built SQL. Follow the §3 verification steps (`.sqlx/` prepare/check, clippy, e2e)
  after any DB change. Details: `libs/repositories/AGENTS.md` (RUST).
- **Workspace lints (root `Cargo.toml`):** `unsafe_code`, `clippy::unwrap_used`
  and `clippy::expect_used` are `deny`. So M-UNSAFE / M-UNSOUND reduce to "no `unsafe`"
  (the one agreed exception: the mmap of the GeoIP database in
  `apps/api-rs/crates/misc/src/geoip.rs`), and
  M-PANIC-ON-BUG does not license `unwrap()`/`expect()`: return an error, use a
  non-panicking API, or restructure so the invariant is in the type. Any local lint opt-out
  uses `#[expect(..., reason = "...")]` (M-LINT-OVERRIDE-EXPECT), never for these denies
  without the user's agreement. CI runs `cargo clippy --workspace --all-targets
  --all-features -- -D warnings` and `cargo fmt --all --check`.
- **Workspace layout:** crates live at `apps/<app>-rs/` and `libs/<x>/` (sources in
  `libs/<x>/rust/`), not in one flat `crates/` folder (M-CRATES-FLAT-FOLDER); common settings
  and dependency versions still come from the root workspace (M-CARGO-WORKSPACE,
  M-CRATES-IN-WORKSPACE), toolchain from `rust-toolchain.toml`.
- **Apps (`apps/*-rs`):** M-MIMALLOC-APPS and M-TARGET-CPU are not applied unilaterally;
  the allocator and the build target (`x86_64-unknown-linux-gnu`, generic CPU, see
  `.build-app-rust`) are deployment decisions, change them only when asked and with
  measurements. `anyhow` (M-APP-ERROR) is fine at app level, libraries use `thiserror`
  error types (M-ERRORS-CANONICAL-STRUCTS).
- **Dependency boundaries:** follow `docs/rust.md` and the app's `AGENTS.md`;
  use concrete state or focused generic domain contexts according to actual variation.
  A service-wide `D: Deps` is an assembly seam, not a default for business handlers.
  **`apps/parser-rs/AGENTS.md`:** only `app.rs` constructs concrete `Pg*`/`Ch*`/clients;
  one file per default command / variable
  (`META` + `handle`); no I/O before the command lookup on the hot path, check
  `cargo bench -p twir-parser` when touching dispatch/scanner/engine; wire behaviour is a
  contract with the other services (change it only together with them). Other `apps/*-rs` have their own `AGENTS.md`: read it.
- **Idiomatic, not translated:** Rust ports are written as Rust (traits in the libs next to
  their implementations, no TS/Go-shaped adapter layers), which is also M-RUST-SHAPED.

## Most important rules (summary)

Correctness and safety (`references/correctness.md`)
- **M-PANIC-IS-STOP** panics mean "stop the program", never error signalling or control flow.
- **M-PANIC-ON-BUG** detected programming bugs are not `Result` errors; but see the
  unwrap/expect override above.
- **M-PANIC-CONTINUATION** do not catch panics to continue; per-request `catch_unwind` only
  to drain, then restart.
- **M-UNSAFE / M-UNSAFE-IMPLIES-UB / M-UNSOUND** all code must be sound (here: no `unsafe`).

Errors and API shape (`references/libs-ux.md`)
- **M-ERRORS-CANONICAL-STRUCTS** library errors are situation-specific structs (with
  `Backtrace`, `is_xxx()` helpers), implementing `Display`, `Debug`, `std::error::Error`.
- **M-FROM-ERROR** canonical conversions via `From`, not ad-hoc `map_err`.
- **M-DI-HIERARCHY** for (async) dependencies prefer concrete types, then generics, then `dyn Trait`.
- **M-AVOID-WRAPPERS** no `Arc`/`Rc`/`Box`/`RefCell` in public APIs without reason.
- **M-SERVICES-CLONE** service types are cheaply `Clone` (`Arc<Inner>`).
- **M-INIT-BUILDER / M-INIT-CASCADED** builders for types with 4+ initialization
  permutations, cascade instead of long parameter lists; **M-BUILD-RESULT** validate in `.build()`.
- **M-ESSENTIAL-FN-INHERENT** core functionality is inherent, traits forward to it.
- **M-ASYNC-FN** `async fn` over returning `impl Future`; **M-TYPES-SEND** public types and
  futures are `Send`.
- **M-SIMPLE-ABSTRACTIONS** no `Foo<Bar<Baz>>` nesting forced on callers.
- **M-NO-PRELUDE**, **M-NO-GLOB-REEXPORTS**, **M-SINGLE-ITEM-PATH**: one visible path per item.

Universal (`references/universal.md`)
- **M-LOG-STRUCTURED** structured logging with message templates and named events, no
  string formatting into messages, redact sensitive data (`tracing` here);
  **M-LOG-NOT-PRINT** no `println!` in production code.
- **M-PUBLIC-DEBUG** / **M-PUBLIC-DISPLAY** public types are `Debug`, readable ones `Display`
  (sensitive data redacted).
- **M-STRONG-TYPES** / **M-STRONG-TYPES-GUARD** proper type families and newtypes that
  enforce their invariants.
- **M-DOCUMENTED-MAGIC** magic values are named constants with a comment saying why.
- **M-SHORT-NAMES** / **M-WEASEL-WORDS** no `Manager`/`Service`/`Factory`-style filler names.
- **M-REGULAR-FN** prefer free functions over associated functions that do not need `Self`.
- **M-STATIC-VERIFICATION** compiler lints, clippy, rustfmt, cargo-audit etc.
- **M-UPSTREAM-GUIDELINES** follow the Rust API Guidelines, std conventions.

Performance (`references/performance.md`)
- **M-HOTPATH** identify and benchmark the hot path early; **M-THROUGHPUT** batch, avoid
  empty cycles; **M-YIELD-POINTS** long CPU work in async tasks yields.
- **M-INITIAL-CAPACITY**, **M-MEM-REUSE**, **M-BOX-DST**, **M-AVOID-INDIRECTION**,
  **M-FAST-HASHER**, **M-ASYNC-STACK-SIZE** (keep large locals out of hot futures).

Testing and resilience (`references/libs-resilience.md`, `references/ai.md`)
- **M-MOCKABLE-SYSCALLS** I/O behind mockable seams; **M-TEST-UTIL** test helpers behind a
  feature; **M-INTEGRATION-TESTS** under `tests/`; **M-AVOID-STATICS**.
- **M-TAUTOLOGICAL-TESTS** tests check properties/behaviour, not copied constants.

Docs (`references/docs.md`)
- **M-FIRST-DOC-SENTENCE** one-line summary (~15 words); **M-MODULE-DOCS**;
  **M-CANONICAL-DOCS** (Examples / Errors / Panics / Safety sections);
  **M-NO-META-DESIGN-DOCUMENTATION** document the end state, not the journey.

## Index: which reference to read

| File | Read when | Guidelines |
| --- | --- | --- |
| `references/ai.md` | designing APIs/tests agents will work with, any new module | M-DESIGN-FOR-AI, M-NO-META-DESIGN-DOCUMENTATION, M-RUST-SHAPED, M-SINGLE-ITEM-PATH, M-TAUTOLOGICAL-TESTS |
| `references/apps.md` | binaries in `apps/*-rs` | M-APP-ERROR, M-MIMALLOC-APPS, M-TARGET-CPU |
| `references/correctness.md` | panics, error vs bug, unsafe/soundness | M-PANIC-CONTINUATION, M-PANIC-IS-STOP, M-PANIC-MESSAGE, M-PANIC-ON-BUG, M-UNSAFE-IMPLIES-UB, M-UNSAFE, M-UNSOUND |
| `references/docs.md` | writing doc comments / module docs | M-CANONICAL-DOCS, M-DOC-INLINE, M-FIRST-DOC-SENTENCE, M-MODULE-DOCS |
| `references/ffi.md` | FFI / C bindings (rare here) | M-FFI-NAMING, M-FFI-TRANSLATES, M-ISOLATE-DLL-STATE |
| `references/macros.md` | writing `macro_rules!` or proc macros | M-EXAMPLE-OVER-PROC, M-MACRO-HELPERS, M-MACRO-LAST-RESORT, M-MACRO-MAIN-CRATE, M-MACRO-VERSION-PIN, M-MACROS-DONT-LIE, M-PROC-IMPL, M-PROC-IMPLIED-ITEMS |
| `references/performance.md` | hot paths, async tasks, allocations, collections | M-ASYNC-STACK-SIZE, M-AVOID-INDIRECTION, M-BOX-DST, M-FAST-HASHER, M-HOTPATH, M-INITIAL-CAPACITY, M-LOG-OVERHEAD, M-MEM-REUSE, M-SHRINK-TO-FIT, M-THROUGHPUT, M-YIELD-POINTS |
| `references/project.md` | adding crates, editing `Cargo.toml`s | M-CARGO-WORKSPACE, M-CRATES-FLAT-FOLDER, M-CRATES-IN-WORKSPACE, M-LATEST-EDITION, M-MSRV |
| `references/universal.md` | any Rust change (naming, logging, lints, Debug/Display) | M-DOCUMENTED-MAGIC, M-LINT-OVERRIDE-EXPECT, M-LOG-STRUCTURED, M-PUBLIC-DEBUG, M-PUBLIC-DISPLAY, M-REGULAR-FN, M-SHORT-NAMES, M-SMALLER-CRATES, M-STATIC-VERIFICATION, M-UPSTREAM-GUIDELINES, M-WEASEL-WORDS |
| `references/libs-building.md` | cargo features, library defaults, `-sys` crates | M-FEATURES-ADDITIVE, M-OOBE, M-SYS-CRATES |
| `references/libs-interop.md` | public signatures of `libs/*` crates | M-DONT-LEAK-TYPES, M-ESCAPE-HATCHES, M-FOREIGN-REEXPORTS, M-IMPL-ASREF, M-IMPL-IO, M-IMPL-RANGEBOUNDS, M-TYPES-SEND |
| `references/libs-resilience.md` | testability, statics, builders, newtypes, logging | M-AVOID-STATICS, M-BUILD-RESULT, M-INTEGRATION-TESTS, M-LOG-NOT-PRINT, M-MOCKABLE-SYSCALLS, M-NO-GLOB-REEXPORTS, M-STRONG-TYPES-GUARD, M-STRONG-TYPES, M-TEST-UTIL |
| `references/libs-ux.md` | API design: errors, generics vs dyn, builders, services, modules | M-ASYNC-FN, M-AVOID-WRAPPERS, M-BALANCED-MODULES, M-COLLECTION-TRAITS, M-DI-HIERARCHY, M-ERRORS-CANONICAL-STRUCTS, M-ESSENTIAL-FN-INHERENT, M-FROM-ERROR, M-INIT-BUILDER, M-INIT-CASCADED, M-NO-PRELUDE, M-PARAMETER-CONSISTENCY, M-SERVICES-CLONE, M-SIMPLE-ABSTRACTIONS |

Find one rule fast: `grep -n "M-FROM-ERROR" .agents/skills/rust-guidelines/references/*.md`.

When reviewing, cite guideline IDs (e.g. "violates M-PANIC-IS-STOP") so findings are
traceable to the full text.
