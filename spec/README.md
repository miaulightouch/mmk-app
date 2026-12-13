# Specs and oracle tests of the rebuild

The app is rebuilt module by module from a spec (the list is issue #287; each module is a child issue). This folder holds
a module's spec, `spec/<module>.md`, and this page, the convention every module follows. Method in one line: the old
code is the oracle; a new implementation is written blind from the spec; the two are compared on the same inputs; a
state-aware generator and mutation testing show the comparison is strong enough.

## The fixed baseline

The old implementation is the tag `oracle-v0` (issue #291 records its commit). It is never moved: a module's tests compare
against that code and nothing newer, not against the previous round's output.

## A module's work, in order

1. **Spec**: `spec/<module>.md`, written from the old code and marked as such. Every rule says whether it is read from the
   source or inferred; an inferred one is marked 「推論」 in the spec and in the code, and becomes a fact or is removed
   once evidence exists.
2. **Blind implementation**: written from the spec only. The implementer sees no old function bodies and no oracle.
3. **Oracle copy**: the old module's code, copied from the tag into the module's tests as a test-only `oracle_v0`, never
   edited. Where it lives:
   - `meter`: under `meter/tests/` (a folder `meter/tests/oracle_v0/`). Not under `meter/src/`: `meter/build.rs` hashes
     `meter/src`, `proto/src` and `proto/proto` into `RULES_VERSION`, so a copy there would change it.
   - `ext`: under `ext/tests/oracle_v0/`.
   - `src-tauri`: under `src-tauri/tests/oracle_v0/`. A module the crate does not export is reached by compiling the
     copy inside the library's own test build: `lib.rs` has one `#[cfg(test)] #[path = "../tests/oracle_v0/mod.rs"] mod
     oracle_v0;`, and `mod.rs` lists the copies and the diff tests. What a copy reaches through `crate::` (other modules)
     is the real code, so the seam is shared and only the module under test is compared. Where a module keeps
     process-wide state that other tests would disturb (the log's statics and panic hook), its diff test is a test binary
     of its own (`src-tauri/tests/<module>.rs`) that includes the old and the new file with `#[path]` and gives the
     few things they reach through `crate::` itself. A copy is the old file at the tag with its `tests` module removed
     (the new tests replace it); nothing else is changed.
4. **Diff tests**: new and old get the same input and must give the same output, byte for byte where the output is bytes
   or JSON. Inputs are the fixed ones the module's issue names, and proptest ones. Where the module keeps state, the
   generator is a state machine (operations in a shrinkable order), not a list of independent cases; the ADR for the
   rebuild path found that real recordings alone kill 2 of 7 mutants and a state-aware generator 6 of 7.
5. **Wiring**: the new tests run in the test run that `ci-ok` gates, and the old tests they replace are deleted in the same
   pull request.
6. **Mutation testing**: when the spec is complete, run the `Mutants` workflow by hand (package, source file, test filter),
   post caught and missed numbers on the module's issue, and add a test for every real gap.
7. **Differences** between new and old are listed one by one with their evidence. Until a difference is evidenced,
   behaviour stays identical, and a suspicion about the old code goes to an issue of its own.

## Inputs

No captured data and no game data enters this repository (it is public; captures hold other players' data). What exists:

- `mmk-testkit` (`testkit/`), a dev-dependency of `meter`, `ext` and `src-tauri`: builders of the core's events
  (`events`), proptest strategies of sessions (`sessions`), extensions in folder and zip form (`ext`), and `core_dll()`.
- The views in `e2e/fixtures` (made-up names), as fixed outputs of a fight's numbers.
- The app handle without a window, `tauri::test::mock_app`, for what is sent through it (`web.rs` already uses it).
- Temporary folders (`tempfile`, a dependency of the app) for the modules that read and write files.

Real captures stay a local check on the maintainer's machine (the `fixture-gen` path, `src-tauri/src/e2e_fixtures.rs`).
It is not part of the gate.

## Seeds

- A pull request's run (`ci.yml`) and the `Mutants` workflow use a fixed seed: `PROPTEST_RNG_SEED=1`, so a run repeats.
- `daily.yml` runs `cargo test --workspace` each day with a new seed (the day's time in seconds, printed in the log) and
  5,000 cases. A failure there is a case the fixed seed has not reached: put it in the module's tests as a regression,
  then fix the cause.

## A core for the tests that need one

The core binding, the engine and `--rebuild` run against `mmk_core.dll`. Decision (made in #291): a test that needs a core
uses a **real released core**, not a stub, because the old and the new code are compared on what the actual core says, and
a stub would have to be kept equal to it. CI gets it from this repository's own releases (the app's releases carry
`core-vX.Y.Z`, as `src-tauri/src/core_dl.rs` says), puts its path in `MMK_CORE_DLL`, and `mmk_testkit::core_dll()` finds
it; a test skips when there is none. The download step is added to `ci.yml` and `daily.yml` by the first module issue that
has such a test (#309); this issue provides the helper and the decision only. The core is Windows only, so these tests run
in the Windows job.

## Mutation workflow

`Actions → Mutants → Run workflow`: the crate, the module's source file from the repository root and a name filter of its
tests. It runs on a GitHub-hosted runner (never self-hosted: this repository is public), Windows for `mmk` and Linux for
`mmk-meter` and `mmk-ext`, and uploads `mutants.out`. It is not a gate.
