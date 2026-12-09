"""Certificação discreta: dados incompletos não são evidência de segurança."""
import itertools
import math

SPECIES = ("generic", "generic_swapped", "generic_wide10", "generic_wide20")
PROTOCOLS = ("rest", "post_brake", "moving")
SPEEDS = (0., 15., 25., 35., 45.)
RATES = (.01, .02, .03, .04, .06, .08, .12, .2, .3)
SIGNED_RATES = tuple(-r for r in reversed(RATES)) + RATES


def validate_grid(rows):
    expected = set(itertools.product(SPECIES, PROTOCOLS, SPEEDS, SIGNED_RATES))
    actual = set()
    for row in rows:
        name, protocol = row["species"], row["protocol"]
        v, omega = float(row["v"]), float(row["omega"])
        key = (name, protocol, v, omega)
        if key not in expected or key in actual:
            raise ValueError(f"célula inesperada ou duplicada: {key}")
        clearance = float(row["min_clearance_px"])
        if not math.isfinite(clearance) or clearance < 0 or int(row["violations"]) < 0:
            raise ValueError(f"medição inválida: {key}")
        yaw_v = float(row["yaw_phase_v"])
        if yaw_v != (0. if protocol == "post_brake" else v):
            raise ValueError(f"velocidade de guinada incoerente: {key}")
        actual.add(key)
    missing = expected - actual
    if missing:
        raise ValueError(f"grade incompleta: {len(missing)} células ausentes; exemplo {min(missing)}")


def envelope(cases, sign):
    """Maior prefixo medido e seguro em todas as condições selecionadas."""
    conditions = {(r["protocol"], float(r["v"])) for r in cases}
    if not conditions:
        raise ValueError("nenhuma condição para certificação")
    accepted = 0.
    for rate in RATES:
        cell = [r for r in cases if float(r["omega"]) == sign * rate]
        present = {(r["protocol"], float(r["v"])) for r in cell}
        if present != conditions or len(cell) != len(conditions):
            raise ValueError(f"taxa {sign * rate}: condições ausentes ou duplicadas")
        if any(int(r["violations"]) or float(r["min_clearance_px"]) < 8 for r in cell):
            break
        accepted = rate
    return accepted


def moving_cap(moving):
    """Teto absoluto; os limites locais continuam sendo aplicados pelo navegador."""
    return max(float(r[k]) for r in moving for k in ("safe_cw", "safe_ccw"))


def publishable(stationary, moving):
    """Zero permanece no CSV, mas não é uma configuração navegável válida."""
    return all(float(r[k]) > 0 for r in [stationary, *moving]
               for k in ("safe_cw", "safe_ccw"))
