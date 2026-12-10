# B4b: spatial settling and visual failure replay

The earlier patch used the wrong predecessor of `validate_start`; base
050bad6415e6bd42147768c4d6ae6bacf42fa978 contains `estimate_range` there.
The original start predicate is now queried, unchanged, before attempting a
prepared launch. The 120 tick budget and terrestrial fallback remain intact.
The failed directed scenario must still launch, land and capture; no tolerance
or mechanical solver is changed. The rejection reason is a hypothesis until
verified experimentally.

Run `python3 tools/b4b_visual.py` before the longer hunt runner. Even on a
nonzero test exit it preserves the log and renders actual committed 60 Hz
spatial frames, with measured body and leg joints (not 960 Hz substeps).
The prey marker represents the scripted stimulus, not an ecological replay.
The viewer is diagnostic and cannot promote a failing test to PASS.
