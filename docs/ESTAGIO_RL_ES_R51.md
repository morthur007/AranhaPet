# ES-R5.1 — authority before residual optimization

Experimental only. R5 remains byte-for-byte compatible; this introduces a new
binary and an outer checksummed checkpoint. There are no changes to the R5
simulator, observations, reward, anatomy, presets, clocks, or spatial gates.

## Migration

Import the R5 champion, preserve all 7,426 weights, discard the old exploration
center, reset sigma and promotion/stagnation counters. Keep the generation
number; requalify at min(old frontier, 1). Level 0 keeps full authority. Every A5
level starts with zero authority. New checkpoint required; never overwrite R5.

Each level stores five coefficients [0,1]: longitudinal offset, lateral offset,
duration, height, early start. Early start has a threshold 1-alpha (zero
explicitly disables it); multiplying a positive activation would not disable a
discrete event. Full authority reproduces R5 actions; zero authority invokes
exactly the R5 no-policy path. No online shield or conditional override is
introduced. Authority is the same for both suspension cells at a given level.

## Admission

First test the existing hybrid on paired selection, independent confirmation,
and a fixed archive in new seed domains. Evaluate the pure baseline on all
those exact seeds. An admissible candidate cannot regress compared with the
baseline's temporal survival or speed attainment in any sampled cell. Previous
qualified cells must retain their thresholds. Rank by guard then existing R5
maximin, mean, reward, and finally lower authority. If the incumbent passes,
verify with independent holdout rather than perturbing it immediately. Three
misses without a promotion streak trigger exploration.

Before ES, test the frontier's zero/full, intermediate scales, individual
categories and coordinate moves. Select at most three finalists for independent
confirmation and archive. If none is accepted, run the existing multiscale
antithetic ES with a small nonzero exploratory authority on the frontier if
needed; the protected champion is not changed by exploration. Checkpoint
replacement requires improvement on selection, no regression in rank on the
other two suites, and the baseline and retention gates in all three. The
baseline-relative guard is empirical, not an out-of-sample guarantee. When
baseline and previous-level requirements conflict, training may stall rather
than relax the gates.

Promotion still requires all strata to exceed the stored R5 threshold and
speed gate in all four suites for the same champion, three consecutive
validations by default. Holdout is not used to select a proposal. Sigma is not
shrunk based only on selection; restart around champion after 25 misses.
Baseline references are reevaluated each generation, including older levels.

## Commands

```
cargo fmt --all
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --release --locked -p spider-train
cargo build --release --locked -p spider-train --bin spider-train-r51
old=artifacts/es-phidippus-r5.best-01.txt
source_commit=$(sed -n 's/^commit=//p' "$old" | head -n1)
SPIDER_TRAIN_THREADS=20 target/release/spider-train-r51 eval --species phidippus_regius --checkpoint "$old" --source-commit "$source_commit" --episodes 128 --seconds 20 --seed 87654321
SPIDER_TRAIN_THREADS=20 target/release/spider-train-r51 train --species phidippus_regius --warm-start "$old" --source-commit "$source_commit" --generations 500 --checkpoint artifacts/es-phidippus-r51.txt
```

Evaluation of a legacy R5 file in the R5.1 binary means the imported hybrid,
not the original full-authority R5 policy. The original binary remains available
for comparison. Resume with `train --resume --checkpoint ...` and explicit
`--source-commit` if revision changed. The imported R5 settings remain in effect.

## Diagnostic runner

```
bash tools/run_spider_train_r51_audit.sh artifacts/es-phidippus-r51.best-01.txt phidippus_regius
```

Pairs by exact episode seed, level and suspension; select failures, wins,
regressions and complete ties. Trace replays are checked against independent
rollouts (hash, reward, ticks, faults). Reuse the R4 spatial renderer with a
per-frame support/pose sidecar, real clock, COM and support polygon. Metrics
include touchdown-to-touchdown cadence, stance, swing, duty, body-relative
AEP/PEP, displacement per cycle, and minimum signed support margin. Exclude
truncated/invalid cycles; an absent margin (fewer than three hull vertices) is
not zero. No measurements alter training or adjudicate a new mechanical gate.
