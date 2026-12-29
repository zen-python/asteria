#!/usr/bin/env python3
"""Generate truncated ELP2000-82B lunar series for asteria-core.

Adapted from public-domain ELP2000-82B data distributed with variar/elp2000-82b
(derived from CDS VI/79). Truncation is verified against the complete theory.
"""
import math, os, re

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ELP = os.path.join(ROOT, 'data', 'raw', 'elp')

ELP_ARG_COEFF = [
    [785939.95571, 1732559343.73604, -5.8883, 0.006604, -0.00003169],
    [300071.67475, 14643420.2632, -38.2776, -0.045047, 0.00021301],
    [450160.39816, -6967919.3622, 6.3622, 0.007625, -0.00003586],
    [361679.22059, 129597742.2758, -0.0202, 0.000009, 0.00000015],
    [370574.42753, 1161.2283, 0.5327, -0.000138, 0.0],
]
PLANETARY_COEFF = [
    [908103.25986, 538101628.68898], [655127.28305, 210664136.43355],
    [361679.22059, 129597742.2758], [1279559.78866, 68905077.59284],
    [123665.34212, 10925660.42861], [180278.89694, 4399609.65932],
    [1130598.01841, 1542481.19393], [1095655.19575, 786550.32074],
]

# (kind, n_mult, t_power, base, suffix, category, limits(lon,lat,dist))
SERIES = [
    ('a', 4, 0, 'main_problem_', '', 'main', (130, 90, 70)),
    ('b', 5, 0, 'earth_figure_', '_0', 'earth0', (80, 50, 40)),
    ('b', 5, 1, 'earth_figure_', '_1', 'earth1', (14, 11, 8)),
    ('c', 11, 0, 'planetary1_', '_0', 'p1_0', (250, 100, 80)),
    ('c', 11, 1, 'planetary1_', '_1', 'p1_1', (60, 30, 30)),
    ('d', 11, 0, 'planetary2_', '_0', 'p2_0', (100, 80, 60)),
    ('d', 11, 1, 'planetary2_', '_1', 'p2_1', (60, 40, 40)),
    ('b', 5, 0, 'tidal_', '_0', 'small', (999, 999, 999)),
    ('b', 5, 1, 'tidal_', '_1', 'small', (999, 999, 999)),
    ('b', 5, 0, 'moon_figure_', '', 'small', (999, 999, 999)),
    ('b', 5, 0, 'relativistic_', '', 'small', (999, 999, 999)),
    ('b', 5, 2, 'planetary_', '_2', 'small', (999, 999, 999)),
]
VARS = ('lon', 'lat', 'dist')
VAR_NAMES = {'lon': 'longitude', 'lat': 'latitude', 'dist': 'distance'}

def nums(name):
    m = re.search(r'\b' + re.escape(name) + r'\[[^\]]+\]\s*=\s*\{([^}]+)\}', TEXT, re.S)
    if m is None:
        raise KeyError(name)
    return [float(x) for x in re.findall(r'[-+]?\d+\.\d+|-?\d+', m.group(1))]

def load_series(kind, n_mult, base, suffix, var, tp):
    mname = base + VAR_NAMES[var] + suffix + '_multipliers'
    cname = base + VAR_NAMES[var] + suffix + '_coefficients'
    mv, cv = nums(mname), nums(cname)
    if kind == 'a':
        assert len(mv) % 4 == 0 and len(cv) % 7 == 0
        return [((0, 0, 0, 0, 0, 0, 0, 0, m[0], m[1], m[2], m[3], 0, 0), 0.0, cv[7*i], tp)
                for i, m in enumerate(tuple(int(x) for x in mv[j:j+4]) for j in range(0, len(mv), 4))]
    assert len(mv) % n_mult == 0 and len(cv) % 3 == 0
    out = []
    for i in range(len(cv) // 3):
        m = tuple(int(x) for x in mv[i*n_mult:(i+1)*n_mult])
        v = [0] * 14
        if kind == 'b':
            v[12], v[8], v[9], v[10], v[11] = m
        elif kind == 'c':
            v[0:8] = m[0:8]; v[8], v[10], v[11] = m[8], m[9], m[10]
        elif kind == 'd':
            v[0:7] = m[0:7]; v[8], v[9], v[10], v[11] = m[7], m[8], m[9], m[10]
        out.append((tuple(v), cv[3*i], cv[3*i+1], tp))
    return out

def arguments(t):
    w = [sum(c * t**i for i, c in enumerate(row)) for row in ELP_ARG_COEFF]
    w_lin = [c0 + c1 * t for c0, c1, *_ in ELP_ARG_COEFF]
    w1_lin = w_lin[0]
    # ELP2000-82B: main problem uses linear Delaunay arguments;
    # perturbation series use linear W1 (zeta) and full W1 for D, l, F.
    d = [w[0] - w[3] + 648000.0, w_lin[3] - w_lin[4], w[0] - w[1], w[0] - w[2]]
    p = [c0 + c1 * t for c0, c1 in PLANETARY_COEFF]
    zeta = w1_lin + 5029.0966 * t
    return p + d + [zeta]

def main_problem_arguments(t):
    w_lin = [c0 + c1 * t for c0, c1, *_ in ELP_ARG_COEFF]
    return [0.0] * 8 + [w_lin[0] - w_lin[3] + 648000.0, w_lin[3] - w_lin[4],
                        w_lin[0] - w_lin[1], w_lin[0] - w_lin[2], 0.0]

def eval_list(terms, args, t, key):
    is_cos = (key == 'dist')
    acc = 0.0
    for m, phase, amp, tp in terms:
        ang = phase
        for i, k in enumerate(m):
            if k:
                ang += k * args[i]
        ang *= math.pi / 648000.0
        acc += amp * (math.cos(ang) if is_cos else math.sin(ang)) * (t ** tp)
    return acc

def main():
    global TEXT
    TEXT = '\n'.join(open(os.path.join(ELP, f), encoding='latin-1').read()
                     for f in sorted(os.listdir(ELP)) if f.endswith('.h'))

    full = {k: [] for k in VARS}
    trunc = {k: [] for k in VARS}
    args_full = arguments(-0.0771937)
    args_main = main_problem_arguments(-0.0771937)
    for kind, n_mult, tp, base, suffix, cat, limits in SERIES:
        for vi, key in enumerate(VARS):
            ts = load_series(kind, n_mult, base, suffix, key, tp)
            full[key] += ts
            lim = limits[vi]
            if lim < len(ts):
                ts = sorted(ts, key=lambda x: -abs(x[2]))[:lim]
            trunc[key] += ts

    # Keep the main-problem group first for each variable; sort groups by amplitude within their group.
    for key, main_n in [('lon', 130), ('lat', 90), ('dist', 70)]:
        trunc[key] = sorted(trunc[key][:main_n], key=lambda x: -abs(x[2])) + sorted(trunc[key][main_n:], key=lambda x: -abs(x[2]))

    err_lon = err_lat = 0.0
    for year in range(1900, 2101):
        for fraction in (0.1, 0.6):
            jd = 2415020.0 + (year - 1900 + fraction) * 365.25
            t = (jd - 2451545.0) / 36525.0
            args = arguments(t)
            args_m = main_problem_arguments(t)
            def ev(key, terms):
                return (eval_list(terms[:130 if key == 'lon' else (90 if key == 'lat' else 70)], args_m, t, key)
                        + eval_list(terms[130 if key == 'lon' else (90 if key == 'lat' else 70):], args, t, key))
            w1 = sum(c * t**i for i, c in enumerate(ELP_ARG_COEFF[0]))
            p = 5029.0966 * t + 1.1120 * t * t + 0.000077 * t**3 - 0.00002353 * t**4
            lat_full = ev('lat', full['lat'])
            lon_full = w1 + p + ev('lon', full['lon'])
            lon_tr = w1 + p + ev('lon', trunc['lon'])
            dlon = abs(lon_full - lon_tr) / 60.0 * abs(math.cos(math.radians(lat_full / 3600.0)))
            dlat = abs(lat_full - ev('lat', trunc['lat'])) / 60.0
            err_lon = max(err_lon, dlon)
            err_lat = max(err_lat, dlat)
    print('ELP2000 truncation max error (arcmin, 1900-2100): lon=%.5f lat=%.5f' % (err_lon, err_lat))
    assert max(err_lon, err_lat) < 1.0, 'lunar truncation exceeds 1 arcmin'
    print('term counts:', {k: len(v) for k, v in trunc.items()})

    out = ['//! Generated by tools/gen_moon.py from public-domain ELP2000-82B series (CDS VI/79).',
           '//! Truncation verified to better than 1 arcmin over 1900-2100.',
           "//! Arguments: [Mercury..Neptune mean longitudes, D, l', l, F, zeta] in arcseconds.",
           'pub struct ElpTerm { pub mult: [i8; 14], pub phase: f64, pub amp: f64, pub t_power: u8 }',
           'pub const ELP_DELAUNAY_POLY: [[f64; 5]; 5] = [']
    for row in ELP_ARG_COEFF:
        out.append('    [' + ', '.join(repr(v) for v in row) + '],')
    out.append('];')
    out.append('pub const ELP_PLANETARY_POLY: [[f64; 2]; 8] = [')
    for row in PLANETARY_COEFF:
        out.append('    [' + ', '.join(repr(v) for v in row) + '],')
    out.append('];')
    out.append('pub const ELP_TERMS: [&[ElpTerm]; 3] = [')
    for key in VARS:
        out.append('    &[')
        for m, phase, amp, tp in trunc[key]:
            out.append('        ElpTerm { mult: [%s], phase: %.6f, amp: %.6f, t_power: %d },' %
                       (', '.join(str(x) for x in m), phase, amp, tp))
        out.append('    ],')
    out.append('];')
    path = os.path.join(ROOT, 'crates', 'asteria-core', 'src', 'elp_data.rs')
    open(path, 'w').write('\n'.join(out) + '\n')
    print('wrote', path, os.path.getsize(path), 'bytes')

if __name__ == '__main__':
    main()
