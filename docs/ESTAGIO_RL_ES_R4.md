# ES-R4: full-tetrad handoff, contact deadlines, anatomical gates

Experimental only. R1/R2/R3, A5/A6, existing snapshots and certified hash gates are unchanged.
Apply on top of the R3 audit implementation (`es_r2`, `es_r3`, `audit` modules present).

## A. Frozen audit before optimization

`bash tools/run_spider_train_r4_audit.sh artifacts/spider-train-audit-weeXnp phidippus_regius`

This consumes the existing **actual** R3 F/L/V/S trace records, checks metadata,
consecutive ticks and terminal hash, and rebuilds seven anatomical segments per
leg using the same research rig, bounded IK, real recorded foot target and
neutral body height. No replayed neural actions or inferred contact positions.
The original planar proxy violations remain visible; the spatial audit reports
all-leg capsule gap (6 u), radial reach (8 u), joint bounds and segment rate from
`species/biomechanics/generic.ron`, 3D anchor/foot-speed/floor, body ellipsoid
clearance and COM support. Raw IK after bounded failure is diagnostic only.
`planar_only_at_tick` requires both no other planar violation and a valid
spatial sample. It is **not** a proof of valid episode if an earlier spatial
failure exists. `indeterminate_bounded_ik` is not counted as a false positive.
The classifier never invents a pose for a scheduler error without FrameReport.

The HTML uses the actual reconstructed joints; top, lateral and oblique views.
The R4 baseline is a new experimental environment, not the old planar baseline.
The planar scheduler remains responsible for contact sequencing, clamps, anchors
and all other FrameReport invariants. Only `leg_clearance` and `leg_crossing`
are diagnostic rather than terminal in R4, replaced by the 3D gate every tick.
This is neutral-height kinematics, not the full dynamic A6 body suspension,
Stop preview, terrain or force/torque certification. No runtime admission.

## B. Input and output schema

160 inputs = the exact 56 R1 features + 12 per leg (ordered as rig/Simulation)
+ 8 global. Per leg: foot z / BL, remaining swing seconds (including delay),
planned target x/y relative to hip / BL, planned lift height / BL, last tick
foot displacement x/y/z in body axes / BL, nearest anatomical capsule gap / BL,
nearest body capsule/ellipsoid gap / BL, stance deadline / 60 ticks, reach
margin change / BL per tick. The deadline is the first tick of predicted
margin below 8 u under the **current held command**, using actual Body::update
for 60 ticks and immobile world foot. 60 is a censored horizon, not a claim of
safe support for exactly 60 ticks; swing legs use this sentinel. No access to
future commands. Globals: command time left / 3s, max remaining swing seconds
of each group, two current candidate flags, min reach/gap/body-gap / BL.

34 outputs = 8 x (local x/y residual, duration, height) + two group launch
logits. Scale: ±0.10 BL per coordinate, ±0.10s, ±0.05 BL, start logits >0.
Early action chooses the larger positive group output (ties first group); it
is queued for this tick even while another tetrad is swinging. The existing
scheduler still requires group_can_start after contact updates. No overlap,
anchor teleport, bypass of cooldown, forced touchdown or active swing edits.
All eight named residuals are available and start_group consumes only those
of the group actually launched. Existing endpoint/step/duration/lift/speed
clamps are unchanged. In particular, positive lift residual at the existing
height cap saturates; the policy cannot raise the hard gait cap.

New 160->32->34 network: 6,274 parameters. Zero final layer, early fixed bias
-0.10. Warm-start from R1/R2/R3 copies hidden features; new input weights start
at zero. Existing four residual heads duplicate by real species tetrad slots;
nonlinear outputs are approximately rescaled by 0.5 in logit space for doubled
action ranges. Two early heads are reset to zero (small negative fixed bias)
because the audited R2 never requested early launch. This is NOT
hash-equivalent migration.
New checkpoint identity and checksum, separate protected champion and center,
R3 adaptive optimizer with separate seeds. Reuse the R3 train flags; default
sigma 0.02 because the network and action space are larger. Default population
64, 16 episodes per candidate. Start with small smoke training before long run.

## C. Commands

```
cargo fmt --all
bash tools/run_spider_train_r4_checks.sh
bash tools/run_spider_train_r4_audit.sh artifacts/spider-train-audit-weeXnp phidippus_regius
target/release/spider-train-r4 eval --species phidippus_regius --fraction 0.5 --episodes 128 --ticks 1200 --checkpoint artifacts/es-phidippus-r2.best-50.txt --source-commit b04d4983a2d42de8696f44d2dfe52240167bd106
target/release/spider-train-r4 train --species phidippus_regius --warm-start artifacts/es-phidippus-r2.best-50.txt --source-commit b04d4983a2d42de8696f44d2dfe52240167bd106 --level 50 --population 32 --episodes-per-candidate 4 --validation-episodes 16 --generations 20 --checkpoint artifacts/es-phidippus-r4.txt
```

The source commit must match the old checkpoint header (example is the R3
frozen audit's recorded HEAD, not necessarily the checkpoint's actual commit).
Use `--resume --checkpoint artifacts/es-phidippus-r4.txt` for same R4 HEAD.
The new 3D gates and 60-tick forecasts cost CPU. Measure bench for all species;
old planar ticks/s are not a prediction. For fair policy evaluation use the
same seeds/fraction/ticks under the same R4 gate. Frozen audit is a selected
sample, not a statistically representative population estimate.
