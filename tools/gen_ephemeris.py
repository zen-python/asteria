#!/usr/bin/env python3
"""Generate truncated VSOP87D + ELP2000 main-problem series for asteria-core.

Sources (public domain / BSD):
  VSOP87D: Bureau des Longitudes / IMCCE (via ctdk/vsop87)
  ELP2000-82B: Chapront-Touze & Chapront (via variar/elp2000-82b)
Each series is truncated to the largest terms; angular error is verified below.
"""
import math, re, os

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RAW = os.path.join(ROOT, 'data', 'raw')

def parse_vsop(path):
    """Returns {(var, power): [(A, phase, freq), ...]} with terms sorted by |A|."""
    out = {}
    power = None
    var = None
    for line in open(path, encoding='latin-1'):
        if line.startswith(' VSOP87'):
            var = int(line[41])  # 1=L, 2=B, 3=R
            power = int(line[59])
            out[(var, power)] = []
            continue
        if power is None or len(line) < 131:
            continue
        a = float(line[79:97])
        phase = float(line[97:111])
        freq = float(line[111:131])
        if a != 0.0:
            out[(var, power)].append((a, phase, freq))
    for k in out:
        out[k].sort(key=lambda t: -abs(t[0]))
    return out

def eval_vsop(series, T):
    acc = 0.0
    for (var, power), terms in series.items():
        tp = T ** power
        for a, phase, freq in terms:
            acc += a * tp * math.cos(phase + freq * T)
    return acc

def parse_elpmain():
    txt = open(os.path.join(RAW, 'elp', 'mainprob.h'), encoding='latin-1').read()
    def nums(name):
        m = re.search(r'%s\[[^\]]+\]\s*=\s*\{([^}]+)\}' % name, txt)
        return [float(x) for x in re.findall(r'[-+]?\d+\.\d+|-?\d+', m.group(1))]
    def mults(name):
        v = nums(name)
        assert len(v) % 4 == 0, (name, len(v))
        return [tuple(int(x) for x in v[i:i+4]) for i in range(0, len(v), 4)]
    def coefs(name):
        v = nums(name)
        assert len(v) % 7 == 0, (name, len(v))
        return [v[i] for i in range(0, len(v), 7)]
    return {
        'lon': (mults('main_problem_longitude_multipliers'), coefs('main_problem_longitude_coefficients')),
        'lat': (mults('main_problem_latitude_multipliers'), coefs('main_problem_latitude_coefficients')),
        'dist': (mults('main_problem_distance_multipliers'), coefs('main_problem_distance_coefficients')),
    }

ELP_ARG_COEFF = [
    [785939.95571, 1732559343.73604, -5.8883, 0.006604, -0.00003169],
    [300071.67475, 14643420.2632, -38.2776, -0.045047, 0.00021301],
    [450160.39816, -6967919.3622, 6.3622, 0.007625, -0.00003586],
    [361679.22059, 129597742.2758, -0.0202, 0.000009, 0.00000015],
    [370574.42753, 1161.2283, 0.5327, -0.000138, 0.0],
]

def delaunay(t):
    w = [sum(c * t**i for i, c in enumerate(row)) for row in ELP_ARG_COEFF]
    return [w[0] - w[3] + 648000.0, w[3] - w[4], w[0] - w[1], w[0] - w[2]]

def eval_elp_full(elp, t, key):
    args = delaunay(t)
    mult, coef = elp[key]
    is_cos = (key == 'dist')
    f = math.cos if is_cos else math.sin
    acc = 0.0
    for i, (m, a) in enumerate(zip(mult, coef)):
        ang = sum(m[j] * args[j] for j in range(4)) * math.pi / 648000.0
        acc += a * f(ang)
    return acc

def eval_elp_trunc(terms, t, key):
    args = delaunay(t)
    f = math.cos if key == 'dist' else math.sin
    acc = 0.0
    for m, a in terms:
        ang = sum(m[j] * args[j] for j in range(4)) * math.pi / 648000.0
        acc += a * f(ang)
    return acc

def main():
    planets = ['ear','mer','ven','mar','jup','sat','ura','nep']
    # Truncation limits per variable (L, B, R) and T power
    LIM = {1: [28, 10, 5, 3, 2, 2], 2: [16, 6, 3, 2, 2, 2], 3: [22, 10, 5, 3, 2, 2]}
    full = {}
    trunc = {}
    for p in planets:
        s = parse_vsop(os.path.join(RAW, 'vsop87', 'VSOP87D.' + p))
        full[p] = s
        trunc[p] = {}
        for (var, power), terms in s.items():
            trunc[p][(var, power)] = terms[:LIM[var][power]]

    # Check max angular error in arcmin over 1900..2100
    max_err = 0.0
    for year in range(1900, 2101, 5):
        jd = 2415020.0 + (year - 1900) * 365.25
        T = (jd - 2451545.0) / 365250.0
        for p in planets:
            for var in (1, 2):
                a = eval_vsop(full[p], T) if False else sum(
                    a * (T**pw) * math.cos(ph + fq*T)
                    for (v, pw), ts in full[p].items() if v == var
                    for a, ph, fq in ts)
                b = sum(
                    a * (T**pw) * math.cos(ph + fq*T)
                    for (v, pw), ts in trunc[p].items() if v == var
                    for a, ph, fq in ts)
                err = abs(a - b)
                if var == 1:
                    lat = sum(a*(T**pw)*math.cos(ph+fq*T) for (v,pw),ts in full[p].items() if v==2 for a,ph,fq in ts)
                    err *= abs(math.cos(lat))
                max_err = max(max_err, math.degrees(err) * 60.0)
    print('VSOP87D max angular error (arcmin, 1900-2100):', round(max_err, 5))
    assert max_err < 1.0, 'VSOP truncation exceeds 1 arcmin'

    elp = parse_elpmain()
    ELIM = {'lon': 200, 'lat': 120, 'dist': 90}
    elp_trunc = {}
    for key in ('lon', 'lat', 'dist'):
        mult, coef = elp[key]
        pairs = sorted(zip(mult, coef), key=lambda mc: -abs(mc[1]))[:ELIM[key]]
        elp_trunc[key] = pairs
    emax = 0.0
    for year in range(1900, 2101, 2):
        jd = 2415020.0 + (year - 1900) * 365.25
        t = (jd - 2451545.0) / 36525.0
        a = eval_elp_full(elp, t, 'lon')
        b = eval_elp_trunc(elp_trunc['lon'], t, 'lon')
        al = eval_elp_full(elp, t, 'lat')
        bl = eval_elp_trunc(elp_trunc['lat'], t, 'lat')
        emax = max(emax, abs(a - b) / 60.0 * abs(math.cos(math.radians(al))),
                   abs(al - bl) / 60.0)
    print('ELP2000 main-problem max angular error (arcmin, 1900-2100):', round(emax, 5))
    assert emax < 1.0, 'ELP truncation exceeds 1 arcmin'

    out = []
    out.append('#![allow(clippy::approx_constant)]')
    out.append('//! Generated by tools/gen_ephemeris.py from public-domain VSOP87D and ELP2000-82B series.')
    out.append('//! Truncation verified to better than 1 arcmin over 1900-2100.')
    out.append('')
    out.append('pub struct VsopTerm { pub a: f64, pub phase: f64, pub freq: f64, pub power: u8 }')
    out.append('pub type ElpTerm = ([i8; 4], f64); // Delaunay multipliers, amplitude (arcsec)')
    out.append('')
    out.append('pub const VSOP87D: [[&[VsopTerm]; 3]; 8] = [')
    for p in planets:
        out.append('    [ // ' + p)
        for var in (1, 2, 3):
            out.append('        &[')
            for power, lim in enumerate(LIM[var]):
                ts = trunc[p].get((var, power), [])[:lim]
                for a, ph, fq in ts:
                    out.append('            VsopTerm { a: %.11e, phase: %.11f, freq: %.11f, power: %d },' % (a, ph, fq, power))
            out.append('        ],')
        out.append('    ],')
    out.append('];')
    out.append('')
    out.append('pub const ELP_DELAUNAY_POLY: [[f64; 5]; 5] = [')
    for row in ELP_ARG_COEFF:
        out.append('    [' + ', '.join(repr(v) for v in row) + '],')
    out.append('];')
    out.append('')
    out.append('pub const ELP_MAIN: [&[ElpTerm]; 3] = [')
    for key in ('lon', 'lat', 'dist'):
        out.append('    &[')
        for m, a in elp_trunc[key]:
            out.append('        ([%d, %d, %d, %d], %.11f),' % (m[0], m[1], m[2], m[3], a))
        out.append('    ],')
    out.append('];')
    out.append('')
    path = os.path.join(ROOT, 'crates', 'asteria-core', 'src', 'ephemeris_data.rs')
    with open(path, 'w') as f:
        f.write('\n'.join(out))
    print('wrote', path, os.path.getsize(path), 'bytes')

if __name__ == '__main__':
    main()
