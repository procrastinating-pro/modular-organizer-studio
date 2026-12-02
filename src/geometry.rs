//! Generator geometrii.
//!
//! Wszystkie bryły opisywane są jako „kolumny” na prostokątnej siatce o nierównych
//! odstępach: każda komórka siatki to zbiór pionowych przedziałów materiału.
//! Takie podejście daje zawsze szczelną (manifold) siatkę trójkątów, a fazowania
//! i stożki budujemy jako schodki o wysokości warstwy drukarki — po pocięciu przez
//! slicer są nieodróżnialne od skosu, a geometria jest idealnie wyrównana do warstw.
//!
//! Współrzędne wewnętrzne liczone są w mikrometrach (i64), żeby uniknąć błędów
//! zaokrągleń przy łączeniu wierzchołków.

use crate::params::{BaseplateParams, BinParams, LidParams, ModuleKind, PrinterParams, Project, SystemParams};

pub fn um(mm: f32) -> i64 {
    (mm as f64 * 1000.0).round() as i64
}

fn mm(v: i64) -> f32 {
    (v as f64 / 1000.0) as f32
}

#[derive(Default, Clone)]
pub struct Mesh {
    pub tris: Vec<[[f32; 3]; 3]>,
}

impl Mesh {
    pub fn normal(t: &[[f32; 3]; 3]) -> [f32; 3] {
        let a = sub(t[1], t[0]);
        let b = sub(t[2], t[0]);
        let n = cross(a, b);
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if l > 0.0 {
            [n[0] / l, n[1] / l, n[2] / l]
        } else {
            [0.0, 0.0, 1.0]
        }
    }

    /// Objętość z twierdzenia o dywergencji — poprawna tylko dla siatki szczelnej.
    pub fn signed_volume(&self) -> f64 {
        self.tris
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|v| v.map(|x| x as f64));
                (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                    + a[2] * (b[0] * c[1] - b[1] * c[0]))
                    / 6.0
            })
            .sum()
    }
}

/// Każda skierowana krawędź musi mieć dokładnie jedną parę w przeciwnym kierunku.
pub fn is_watertight(mesh: &Mesh) -> bool {
    use std::collections::HashMap;
    let key = |v: [f32; 3]| v.map(f32::to_bits);
    let mut edges: HashMap<([u32; 3], [u32; 3]), i32> = HashMap::with_capacity(mesh.tris.len() * 3);
    for t in &mesh.tris {
        for k in 0..3 {
            let (a, b) = (key(t[k]), key(t[(k + 1) % 3]));
            if a == b {
                return false;
            }
            *edges.entry((a, b)).or_default() += 1;
        }
    }
    edges
        .iter()
        .all(|(&(a, b), &n)| n == 1 && edges.get(&(b, a)).copied() == Some(1))
}

/// Segmenty łuku na 45° narożnika.
const ARC_STEPS: usize = 8;

/// Dodatkowe linie siatki, które po zaokrągleniu dadzą równomiernie podzielony łuk.
fn corner_breaks(len: i64, r: i64) -> Vec<i64> {
    let mut v = Vec::new();
    if r <= 0 {
        return v;
    }
    for k in 0..=ARC_STEPS {
        let th = std::f64::consts::FRAC_PI_4 * k as f64 / ARC_STEPS as f64;
        let off = (r as f64 * (1.0 - th.tan())).round() as i64;
        v.push(off);
        v.push(len - off);
    }
    v
}

/// Zaokrągla narożniki bryły [0,w]×[0,d] promieniem r: w każdym narożnym kwadracie
/// r×r kwadraty współśrodkowe (norma Czebyszewa) przechodzą w okręgi współśrodkowe.
/// Ścianki zachowują grubość, stopki i warga dostają promień R − wcięcie.
/// Odwzorowanie jest ciągłe i różnowartościowe, więc siatka pozostaje szczelna.
fn round_corners(mesh: &mut Mesh, w: f32, d: f32, r: f32) {
    if r <= 0.0 {
        return;
    }
    let (w, d, r) = (w as f64, d as f64, r as f64);
    let corners = [(r, r, -1.0, -1.0), (w - r, r, 1.0, -1.0), (r, d - r, -1.0, 1.0), (w - r, d - r, 1.0, 1.0)];
    for t in mesh.tris.iter_mut() {
        for v in t.iter_mut() {
            let (x, y) = (v[0] as f64, v[1] as f64);
            for &(cx, cy, sx, sy) in &corners {
                let (dx, dy) = (x - cx, y - cy);
                if dx * sx > 0.0 && dy * sy > 0.0 {
                    let k = dx.abs().max(dy.abs()) / dx.hypot(dy);
                    v[0] = (cx + dx * k) as f32;
                    v[1] = (cy + dy * k) as f32;
                    break;
                }
            }
        }
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Bryła opisana kolumnami materiału.
trait ColumnSolid {
    fn breakpoints_x(&self) -> Vec<i64>;
    fn breakpoints_y(&self) -> Vec<i64>;
    /// Przedziały materiału (z_dół, z_góra) w µm dla punktu (x, y) w µm.
    fn column(&self, x: f64, y: f64, out: &mut Vec<(i64, i64)>);
}

fn normalize(v: &mut Vec<(i64, i64)>) {
    v.retain(|(a, b)| b > a);
    v.sort_unstable();
    let mut out: Vec<(i64, i64)> = Vec::with_capacity(v.len());
    for &(a, b) in v.iter() {
        if let Some(last) = out.last_mut()
            && a <= last.1
        {
            last.1 = last.1.max(b);
            continue;
        }
        out.push((a, b));
    }
    *v = out;
}

/// A \ B dla posortowanych, rozłącznych list przedziałów.
fn interval_diff(a: &[(i64, i64)], b: &[(i64, i64)], out: &mut Vec<(i64, i64)>) {
    out.clear();
    for &(mut lo, hi) in a {
        for &(blo, bhi) in b {
            if bhi <= lo || blo >= hi {
                continue;
            }
            if blo > lo {
                out.push((lo, blo));
            }
            lo = lo.max(bhi);
            if lo >= hi {
                break;
            }
        }
        if lo < hi {
            out.push((lo, hi));
        }
    }
}

fn prep_axis(mut v: Vec<i64>, max: i64) -> Vec<i64> {
    v.push(0);
    v.push(max);
    v.retain(|&x| (0..=max).contains(&x));
    v.sort_unstable();
    v.dedup();
    v
}

struct MeshBuilder {
    tris: Vec<[[f32; 3]; 3]>,
}

impl MeshBuilder {
    fn tri(&mut self, a: [i64; 3], mut b: [i64; 3], mut c: [i64; 3], n: [i64; 3]) {
        // Orientacja zgodna z żądaną normalną.
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]].map(|x| x as f64);
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]].map(|x| x as f64);
        let cr = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let d = cr[0] * n[0] as f64 + cr[1] * n[1] as f64 + cr[2] * n[2] as f64;
        if d < 0.0 {
            std::mem::swap(&mut b, &mut c);
        }
        self.tris.push([a.map(mm), b.map(mm), c.map(mm)]);
    }
}

/// Zamienia bryłę kolumnową w szczelną siatkę trójkątów. Zwraca też dokładną objętość (mm³).
/// `corner_r` > 0: komórki w narożnych kwadratach r×r nie są łączone w większe prostokąty
/// (zostaną potem wygięte przez `round_corners`, a wachlarz z wygiętego wielokąta mógłby
/// się zawinąć i utworzyć zakładki).
fn mesh_columns(solid: &dyn ColumnSolid, size_x: i64, size_y: i64, corner_r: i64) -> (Mesh, f64) {
    let xs = prep_axis(solid.breakpoints_x(), size_x);
    let ys = prep_axis(solid.breakpoints_y(), size_y);
    let nx = xs.len() - 1;
    let ny = ys.len() - 1;

    let mut cells: Vec<Vec<(i64, i64)>> = Vec::with_capacity(nx * ny);
    let mut volume_um3 = 0.0f64;
    let mut buf = Vec::new();
    for j in 0..ny {
        let cy = (ys[j] + ys[j + 1]) as f64 * 0.5;
        for i in 0..nx {
            let cx = (xs[i] + xs[i + 1]) as f64 * 0.5;
            buf.clear();
            solid.column(cx, cy, &mut buf);
            normalize(&mut buf);
            let area = ((xs[i + 1] - xs[i]) * (ys[j + 1] - ys[j])) as f64;
            for &(a, b) in &buf {
                volume_um3 += area * (b - a) as f64;
            }
            cells.push(buf.clone());
        }
    }
    let empty: Vec<(i64, i64)> = Vec::new();
    let cell = |i: isize, j: isize| -> &Vec<(i64, i64)> {
        if i < 0 || j < 0 || i >= nx as isize || j >= ny as isize {
            &empty
        } else {
            &cells[j as usize * nx + i as usize]
        }
    };

    // Wysokości wierzchołków na każdej pionowej linii siatki.
    let vid = |i: usize, j: usize| j * (nx + 1) + i;
    let mut vh: Vec<Vec<i64>> = Vec::with_capacity((nx + 1) * (ny + 1));
    for j in 0..=ny {
        for i in 0..=nx {
            let mut h = Vec::new();
            for (di, dj) in [(-1isize, -1isize), (0, -1), (-1, 0), (0, 0)] {
                for &(a, b) in cell(i as isize + di, j as isize + dj) {
                    h.push(a);
                    h.push(b);
                }
            }
            h.sort_unstable();
            h.dedup();
            vh.push(h);
        }
    }

    let mut mb = MeshBuilder { tris: Vec::new() };

    // --- Powierzchnie poziome: zachłanne łączenie prostokątów, wachlarz od środka.
    let mut hz: Vec<(i64, bool, u32, u32)> = Vec::new();
    for j in 0..ny {
        for i in 0..nx {
            for &(a, b) in &cells[j * nx + i] {
                hz.push((b, true, i as u32, j as u32));
                hz.push((a, false, i as u32, j as u32));
            }
        }
    }
    hz.sort_unstable();
    let mut g0 = 0;
    while g0 < hz.len() {
        let (z, up, _, _) = hz[g0];
        let mut g1 = g0;
        while g1 < hz.len() && hz[g1].0 == z && hz[g1].1 == up {
            g1 += 1;
        }
        let group = &hz[g0..g1];
        let imin = group.iter().map(|e| e.2).min().unwrap() as usize;
        let imax = group.iter().map(|e| e.2).max().unwrap() as usize;
        let jmin = group.iter().map(|e| e.3).min().unwrap() as usize;
        let jmax = group.iter().map(|e| e.3).max().unwrap() as usize;
        let bw = imax - imin + 1;
        let bh = jmax - jmin + 1;
        let mut mask = vec![false; bw * bh];
        for e in group {
            mask[(e.3 as usize - jmin) * bw + (e.2 as usize - imin)] = true;
        }
        let n = [0, 0, if up { 1 } else { -1 }];
        // Komórka w narożnym kwadracie (zostanie wygięta) — emitowana pojedynczo.
        let in_corner = |ii: usize, jj: usize| {
            if corner_r <= 0 {
                return false;
            }
            let (i, j) = (imin + ii, jmin + jj);
            let cx = (xs[i] + xs[i + 1]) / 2;
            let cy = (ys[j] + ys[j + 1]) / 2;
            (cx < corner_r || cx > size_x - corner_r) && (cy < corner_r || cy > size_y - corner_r)
        };
        let mergeable = |ii: usize, jj: usize, mask: &[bool]| mask[jj * bw + ii] && !in_corner(ii, jj);
        for jj in 0..bh {
            for ii in 0..bw {
                if !mask[jj * bw + ii] {
                    continue;
                }
                let mut i1 = ii;
                let mut j1 = jj;
                if !in_corner(ii, jj) {
                    while i1 + 1 < bw && mergeable(i1 + 1, jj, &mask) {
                        i1 += 1;
                    }
                    'grow: while j1 + 1 < bh {
                        for t in ii..=i1 {
                            if !mergeable(t, j1 + 1, &mask) {
                                break 'grow;
                            }
                        }
                        j1 += 1;
                    }
                }
                for r in jj..=j1 {
                    for t in ii..=i1 {
                        mask[r * bw + t] = false;
                    }
                }
                let (i0, i1, j0, j1) = (imin + ii, imin + i1, jmin + jj, jmin + j1);
                // Obwód z każdym punktem siatki (brak T-połączeń).
                let mut per: Vec<[i64; 3]> = Vec::new();
                for i in i0..=i1 + 1 {
                    per.push([xs[i], ys[j0], z]);
                }
                for j in j0 + 1..=j1 + 1 {
                    per.push([xs[i1 + 1], ys[j], z]);
                }
                for i in (i0..=i1).rev() {
                    per.push([xs[i], ys[j1 + 1], z]);
                }
                for j in (j0 + 1..=j1).rev() {
                    per.push([xs[i0], ys[j], z]);
                }
                if per.len() == 4 {
                    // W narożu dzielimy wzdłuż przekątnej równoległej do linii |dx| = |dy|
                    // (tam odwzorowanie zaokrąglenia ma załamanie) — inaczej po wygięciu
                    // komórka leżąca na tej linii dałaby zdegenerowany, odwrócony trójkąt.
                    let cx = (xs[i0] + xs[i1 + 1]) / 2;
                    let cy = (ys[j0] + ys[j1 + 1]) / 2;
                    let anti = corner_r > 0 && ((cx < corner_r) != (cy < corner_r));
                    if anti {
                        mb.tri(per[1], per[2], per[3], n);
                        mb.tri(per[1], per[3], per[0], n);
                    } else {
                        mb.tri(per[0], per[1], per[2], n);
                        mb.tri(per[0], per[2], per[3], n);
                    }
                } else {
                    // Środek liczony w µm z połówkami — przesuwamy o całe µm (siatka >= 2 µm).
                    let c = [
                        (xs[i0] + xs[i1 + 1]) / 2,
                        (ys[j0] + ys[j1 + 1]) / 2,
                        z,
                    ];
                    for k in 0..per.len() {
                        mb.tri(c, per[k], per[(k + 1) % per.len()], n);
                    }
                }
            }
        }
        g0 = g1;
    }

    // --- Powierzchnie pionowe.
    let mut diff = Vec::new();
    let strip = |mb: &mut MeshBuilder,
                     p0: [i64; 2],
                     p1: [i64; 2],
                     h0: &[i64],
                     h1: &[i64],
                     lo: i64,
                     hi: i64,
                     n: [i64; 3]| {
        let l0: Vec<i64> = h0.iter().copied().filter(|&h| h >= lo && h <= hi).collect();
        let l1: Vec<i64> = h1.iter().copied().filter(|&h| h >= lo && h <= hi).collect();
        debug_assert!(l0.first() == Some(&lo) && l0.last() == Some(&hi));
        debug_assert!(l1.first() == Some(&lo) && l1.last() == Some(&hi));
        let (mut a, mut b) = (0usize, 0usize);
        while a + 1 < l0.len() || b + 1 < l1.len() {
            let adv_a = if a + 1 >= l0.len() {
                false
            } else if b + 1 >= l1.len() {
                true
            } else {
                l0[a + 1] <= l1[b + 1]
            };
            let va = [p0[0], p0[1], l0[a]];
            let vb = [p1[0], p1[1], l1[b]];
            if adv_a {
                mb.tri(va, vb, [p0[0], p0[1], l0[a + 1]], n);
                a += 1;
            } else {
                mb.tri(va, vb, [p1[0], p1[1], l1[b + 1]], n);
                b += 1;
            }
        }
    };

    // Płaszczyzny x = const.
    for i in 0..=nx {
        for j in 0..ny {
            let a = cell(i as isize - 1, j as isize);
            let b = cell(i as isize, j as isize);
            if a.is_empty() && b.is_empty() {
                continue;
            }
            let p0 = [xs[i], ys[j]];
            let p1 = [xs[i], ys[j + 1]];
            let (h0, h1) = (&vh[vid(i, j)], &vh[vid(i, j + 1)]);
            interval_diff(a, b, &mut diff);
            for &(lo, hi) in diff.iter() {
                strip(&mut mb, p0, p1, h0, h1, lo, hi, [1, 0, 0]);
            }
            interval_diff(b, a, &mut diff);
            for &(lo, hi) in diff.iter() {
                strip(&mut mb, p0, p1, h0, h1, lo, hi, [-1, 0, 0]);
            }
        }
    }
    // Płaszczyzny y = const.
    for j in 0..=ny {
        for i in 0..nx {
            let a = cell(i as isize, j as isize - 1);
            let b = cell(i as isize, j as isize);
            if a.is_empty() && b.is_empty() {
                continue;
            }
            let p0 = [xs[i], ys[j]];
            let p1 = [xs[i + 1], ys[j]];
            let (h0, h1) = (&vh[vid(i, j)], &vh[vid(i + 1, j)]);
            interval_diff(a, b, &mut diff);
            for &(lo, hi) in diff.iter() {
                strip(&mut mb, p0, p1, h0, h1, lo, hi, [0, 1, 0]);
            }
            interval_diff(b, a, &mut diff);
            for &(lo, hi) in diff.iter() {
                strip(&mut mb, p0, p1, h0, h1, lo, hi, [0, -1, 0]);
            }
        }
    }

    (Mesh { tris: mb.tris }, volume_um3 * 1e-9)
}

// ---------------------------------------------------------------------------
// Profil stopki — wspólny dla pojemnika (stopka, warga) i płyty (gniazda).

#[derive(Clone, Debug)]
pub struct FootProfile {
    /// Liczba schodków (= warstw) stopki.
    pub steps: usize,
    /// Wysokości granic schodków, steps + 1 wartości (µm).
    pub zs: Vec<i64>,
    /// Wcięcie stopki względem krawędzi pojemnika na każdym schodku (malejące).
    pub inset: Vec<i64>,
    /// Połowa szerokości stopki pojedynczego modułu na każdym schodku.
    pub half: Vec<i64>,
}

impl FootProfile {
    pub fn new(sys: &SystemParams, pr: &PrinterParams) -> Self {
        let hf = um(sys.foot_height.max(pr.layer_height));
        let steps = ((sys.foot_height / pr.layer_height).round() as usize).max(1);
        let zs = (0..=steps)
            .map(|j| (hf as f64 * j as f64 / steps as f64).round() as i64)
            .collect();
        let it = um(sys.foot_inset);
        let ch = um(sys.foot_chamfer);
        let inset: Vec<i64> = (0..steps)
            .map(|j| {
                if steps > 1 {
                    it + (ch as f64 * (steps - 1 - j) as f64 / (steps - 1) as f64).round() as i64
                } else {
                    it + ch / 2
                }
            })
            .collect();
        let hc = (um(sys.pitch) - um(sys.clearance)) / 2;
        let half = inset.iter().map(|&i| (hc - i).max(500)).collect();
        Self {
            steps,
            zs,
            inset,
            half,
        }
    }

    pub fn height(&self) -> i64 {
        *self.zs.last().unwrap()
    }
}

// ---------------------------------------------------------------------------
// Pojemnik

struct BinSolid {
    nx: i64,
    ny: i64,
    u: i64,
    c: i64,
    hc: i64,
    w: i64,
    d: i64,
    t: i64,
    floor_top: i64,
    h: i64,
    foot: FootProfile,
    div_x: Vec<(i64, i64)>,
    div_y: Vec<(i64, i64)>,
    div_top: i64,
    /// Szerokość wargi na każdym schodku (µm), None = bez wargi.
    lip: Option<Vec<i64>>,
    /// Podparcie wargi pod kątem 45°: (e0, e1, z_start).
    support: Vec<(i64, i64, i64)>,
    /// Promień zaokrąglenia narożników (µm).
    r: i64,
}

fn dividers(len: i64, t: i64, n: u32, dt: i64) -> (Vec<(i64, i64)>, u32, i64) {
    let inner = len - 2 * t;
    let mut n = n.max(1) as i64;
    while n > 1 && (inner - (n - 1) * dt) / n < 3000 {
        n -= 1;
    }
    let cw = (inner - (n - 1) * dt) / n;
    let v = (1..n)
        .map(|k| {
            let x0 = t + k * cw + (k - 1) * dt;
            (x0, x0 + dt)
        })
        .collect();
    (v, n as u32, cw)
}

pub struct BinMetrics {
    pub compartments: (u32, u32),
    /// Światło pojedynczej komory (szer. × gł.) w mm — mierzone między ściankami/przegródkami.
    pub compartment_size: (f32, f32),
    pub lip_top_width: Option<f32>,
    pub lip_base_width: Option<f32>,
    /// Głębokość od wierzchu dna do górnej krawędzi ścianki (bez wargi).
    pub inner_depth: f32,
    /// Całe wnętrze bez przegródek (mm).
    pub inner_size: (f32, f32),
    /// Wysokość przegródek nad dnem (mm).
    pub divider_height: f32,
    /// O ile warga zwęża otwór przy ściankach zewnętrznych (mm na stronę) i od jakiej
    /// wysokości nad dnem zaczyna się zwężenie.
    pub lip_narrowing: Option<(f32, f32)>,
    /// Promień narożnika wewnętrznego (mm), 0 = ostry.
    pub inner_radius: f32,
    /// Środki komór (mm, współrzędne pojemnika) — do etykiet w podglądzie.
    #[cfg_attr(not(test), allow(dead_code))] // sprawdzane w testach geometrii
    pub compartment_centers: Vec<[f32; 2]>,
    /// Wysokość wierzchu dna (mm) — do etykiet.
    pub floor_z: f32,
    /// Pojemność całego wnętrza (ml), z uwzględnieniem przegródek, wargi i zaokrągleń.
    pub cavity_ml: f64,
    /// Pojemność pojedynczej komory (ml, komora prostokątna).
    pub compartment_ml: f64,
}

impl BinSolid {
    fn new(sys: &SystemParams, pr: &PrinterParams, b: &BinParams) -> (Self, BinMetrics) {
        let foot = FootProfile::new(sys, pr);
        let u = um(sys.pitch);
        let c = um(sys.clearance);
        let nx = b.units_x.max(1) as i64;
        let ny = b.units_y.max(1) as i64;
        let w = nx * u - c;
        let d = ny * u - c;
        let t = um(b.wall).clamp(200, w.min(d) / 4);
        let hf = foot.height();
        let floor_top = hf + um(b.floor.max(pr.layer_height));
        let h = (b.height_units.max(1) as i64 * um(sys.height_unit)).max(floor_top + um(pr.layer_height) * 2);
        let dt = um(b.divider).max(200);
        let (div_x, cx, cwx) = dividers(w, t, b.compartments_x, dt);
        let (div_y, cy, cwy) = dividers(d, t, b.compartments_y, dt);
        let div_top =
            floor_top + ((h - floor_top) as f64 * b.divider_height.clamp(0.1, 1.0) as f64).round() as i64;

        let sc = um(sys.socket_clearance);
        let (lip, support) = if b.stacking_lip {
            let lw: Vec<i64> = foot.inset.iter().map(|&i| i - sc).collect();
            let mut support = Vec::new();
            let s = lw[0] - t;
            if s > 0 {
                let layer = um(pr.layer_height).max(1);
                let ms = ((s + layer - 1) / layer).max(1);
                let e = |m: i64| t + (s as f64 * m as f64 / ms as f64).round() as i64;
                for m in 0..ms {
                    let z = (h - (lw[0] - e(m + 1))).max(floor_top);
                    if z < h {
                        support.push((e(m), e(m + 1), z));
                    }
                }
            }
            (Some(lw), support)
        } else {
            (None, Vec::new())
        };

        let r = um(sys.corner_radius).clamp(0, (w.min(d) / 2 - 500).min((u - c) / 2)).max(0);
        let centers = |n: u32, cw: i64| -> Vec<f32> {
            (0..n as i64).map(|k| mm(t + k * (cw + dt) + cw / 2)).collect()
        };
        let (ccx, ccy) = (centers(cx, cwx), centers(cy, cwy));
        let depth = h - floor_top;
        let metrics = BinMetrics {
            compartments: (cx, cy),
            compartment_size: (mm(cwx), mm(cwy)),
            lip_top_width: lip.as_ref().map(|l| mm(*l.last().unwrap())),
            lip_base_width: lip.as_ref().map(|l| mm(l[0])),
            inner_depth: mm(depth),
            inner_size: (mm(w - 2 * t), mm(d - 2 * t)),
            divider_height: mm(div_top - floor_top),
            lip_narrowing: support
                .first()
                .map(|&(_, _, z)| (mm(lip.as_ref().unwrap()[0] - t), mm(z - floor_top))),
            inner_radius: mm((r - t).max(0)),
            compartment_centers: ccy
                .iter()
                .flat_map(|&y| ccx.iter().map(move |&x| [x, y]))
                .collect(),
            floor_z: mm(floor_top),
            cavity_ml: 0.0,
            compartment_ml: cwx as f64 * cwy as f64 * depth as f64 * 1e-12,
        };
        (
            Self {
                nx,
                ny,
                u,
                c,
                hc: (u - c) / 2,
                w,
                d,
                t,
                floor_top,
                h,
                foot,
                div_x,
                div_y,
                div_top,
                lip,
                support,
                r,
            },
            metrics,
        )
    }

    fn total_height(&self) -> i64 {
        match &self.lip {
            Some(lw) => {
                let n = lw.iter().take_while(|&&v| v > 0).count();
                self.h + self.foot.zs[n]
            }
            None => self.h,
        }
    }

    fn axis_breaks(&self, len: i64, units: i64, divs: &[(i64, i64)]) -> Vec<i64> {
        let mut v = vec![self.t, len - self.t];
        v.extend(corner_breaks(len, self.r));
        for ux in 0..units {
            let cx = ux * self.u + self.hc;
            for &h in &self.foot.half {
                v.push(cx - h);
                v.push(cx + h);
            }
        }
        for &(a, b) in divs {
            v.push(a);
            v.push(b);
        }
        if let Some(lw) = &self.lip {
            for &l in lw {
                if l > 0 {
                    v.push(l);
                    v.push(len - l);
                }
            }
            for &(e0, e1, _) in &self.support {
                v.extend([e0, e1, len - e0, len - e1]);
            }
        }
        v
    }

    /// Objętość pustej przestrzeni wewnątrz (mm³) od wierzchu dna do górnej krawędzi
    /// ścianki: odejmuje przegródki, podparcie wargi i zaokrąglone narożniki wewnętrzne.
    fn cavity_mm3(&self) -> f64 {
        let xs = prep_axis(self.breakpoints_x(), self.w);
        let ys = prep_axis(self.breakpoints_y(), self.d);
        let (lo, hi) = (self.floor_top, self.h);
        let mut buf = Vec::new();
        let mut vol = 0.0f64;
        for j in 0..ys.len() - 1 {
            let y = (ys[j] + ys[j + 1]) as f64 / 2.0;
            for i in 0..xs.len() - 1 {
                let x = (xs[i] + xs[i + 1]) as f64 / 2.0;
                let e = x.min(self.w as f64 - x).min(y).min(self.d as f64 - y);
                if e < self.t as f64 {
                    continue;
                }
                buf.clear();
                self.column(x, y, &mut buf);
                normalize(&mut buf);
                let solid: i64 = buf.iter().map(|&(a, b)| (b.min(hi) - a.max(lo)).max(0)).sum();
                vol += ((xs[i + 1] - xs[i]) * (ys[j + 1] - ys[j])) as f64 * (hi - lo - solid) as f64;
            }
        }
        let ri = (self.r - self.t).max(0) as f64;
        vol -= 4.0 * (1.0 - std::f64::consts::FRAC_PI_4) * ri * ri * (hi - lo) as f64;
        vol * 1e-9
    }

    fn foot_bottom(&self, p: f64, units: i64) -> usize {
        let ux = ((p + self.c as f64 / 2.0) / self.u as f64).floor().clamp(0.0, (units - 1) as f64);
        let cx = ux * self.u as f64 + self.hc as f64;
        let dp = (p - cx).abs();
        self.foot
            .half
            .iter()
            .position(|&h| dp < h as f64)
            .unwrap_or(self.foot.steps)
    }
}

impl ColumnSolid for BinSolid {
    fn breakpoints_x(&self) -> Vec<i64> {
        self.axis_breaks(self.w, self.nx, &self.div_x)
    }

    fn breakpoints_y(&self) -> Vec<i64> {
        self.axis_breaks(self.d, self.ny, &self.div_y)
    }

    fn column(&self, x: f64, y: f64, out: &mut Vec<(i64, i64)>) {
        // Stopka: kolumna zaczyna się na pierwszym schodku, który obejmuje oba kierunki.
        let jx = self.foot_bottom(x, self.nx);
        let jy = self.foot_bottom(y, self.ny);
        let zbot = self.foot.zs[jx.max(jy)];

        let e = x.min(self.w as f64 - x).min(y).min(self.d as f64 - y);
        let mut top = self.floor_top;
        if e < self.t as f64 {
            top = self.h;
        } else {
            let in_div = self.div_x.iter().any(|&(a, b)| x > a as f64 && x < b as f64)
                || self.div_y.iter().any(|&(a, b)| y > a as f64 && y < b as f64);
            if in_div {
                top = top.max(self.div_top);
            }
        }
        out.push((zbot, top));

        if let Some(lw) = &self.lip {
            for &(e0, e1, z) in &self.support {
                if e >= e0 as f64 && e < e1 as f64 {
                    out.push((z, self.h));
                }
            }
            let n = lw.iter().take_while(|&&l| e < l as f64).count();
            if n > 0 {
                out.push((self.h, self.h + self.foot.zs[n]));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Płyta bazowa

struct BaseplateSolid {
    nx: i64,
    ny: i64,
    u: i64,
    m: i64,
    fb: i64,
    foot: FootProfile,
    pocket: Vec<i64>,
    r: i64,
}

impl BaseplateSolid {
    fn new(sys: &SystemParams, pr: &PrinterParams, b: &BaseplateParams) -> Self {
        let foot = FootProfile::new(sys, pr);
        let u = um(sys.pitch);
        let sc = um(sys.socket_clearance);
        let pocket = foot.half.iter().map(|&h| (h + sc).min(u / 2 - 200)).collect();
        let nx = b.units_x.max(1) as i64;
        let ny = b.units_y.max(1) as i64;
        let m = um(b.margin.max(0.0));
        // Promień współśrodkowy z narożnikiem pojemnika stojącego w rogu płyty.
        let r = if sys.corner_radius > 0.0 {
            (um(sys.corner_radius) + m + um(sys.clearance) / 2).min((nx.min(ny) * u + 2 * m) / 2 - 500)
        } else {
            0
        };
        Self {
            nx,
            ny,
            u,
            m,
            fb: um(b.floor.max(0.0)),
            foot,
            pocket,
            r,
        }
    }

    fn size(&self) -> (i64, i64, i64) {
        (
            self.nx * self.u + 2 * self.m,
            self.ny * self.u + 2 * self.m,
            self.fb + self.foot.height(),
        )
    }

    fn breaks(&self, units: i64) -> Vec<i64> {
        let mut v = vec![self.m, self.m + units * self.u];
        v.extend(corner_breaks(units * self.u + 2 * self.m, self.r));
        for ux in 0..units {
            let cx = self.m + ux * self.u + self.u / 2;
            for &p in &self.pocket {
                v.push(cx - p);
                v.push(cx + p);
            }
        }
        v
    }

    fn open_from(&self, p: f64, units: i64) -> Option<usize> {
        let g = p - self.m as f64;
        if g < 0.0 || g > (units * self.u) as f64 {
            return None;
        }
        let ux = (g / self.u as f64).floor().clamp(0.0, (units - 1) as f64);
        let cx = ux * self.u as f64 + self.u as f64 / 2.0;
        let dp = (g - cx).abs();
        self.pocket.iter().position(|&h| dp < h as f64)
    }
}

impl ColumnSolid for BaseplateSolid {
    fn breakpoints_x(&self) -> Vec<i64> {
        self.breaks(self.nx)
    }

    fn breakpoints_y(&self) -> Vec<i64> {
        self.breaks(self.ny)
    }

    fn column(&self, x: f64, y: f64, out: &mut Vec<(i64, i64)>) {
        let top = self.fb + self.foot.height();
        let j = match (self.open_from(x, self.nx), self.open_from(y, self.ny)) {
            (Some(a), Some(b)) => a.max(b),
            _ => self.foot.steps,
        };
        let z = if j >= self.foot.steps {
            top
        } else {
            self.fb + self.foot.zs[j]
        };
        out.push((0, z));
    }
}

// ---------------------------------------------------------------------------
// Pokrywa-siatka (adapter do piętrowania mieszanych rozmiarów)

/// Indeks modułu i odległość od jego środka w osi (współrzędne pojemnika: krawędź = 0).
fn unit_dist(p: f64, u: i64, c: i64, hc: i64, units: i64) -> f64 {
    let ux = ((p + c as f64 / 2.0) / u as f64).floor().clamp(0.0, (units - 1) as f64);
    (p - (ux * u as f64 + hc as f64)).abs()
}

struct LidSolid {
    nx: i64,
    ny: i64,
    u: i64,
    c: i64,
    hc: i64,
    w: i64,
    d: i64,
    /// Wierzch dna = spód gniazd.
    base: i64,
    foot: FootProfile,
    /// Połowa szerokości gniazda na każdym schodku (stopka + luz gniazda).
    pocket: Vec<i64>,
    r: i64,
}

impl LidSolid {
    fn new(sys: &SystemParams, pr: &PrinterParams, l: &LidParams) -> Self {
        let foot = FootProfile::new(sys, pr);
        let u = um(sys.pitch);
        let c = um(sys.clearance);
        let sc = um(sys.socket_clearance);
        let nx = l.units_x.max(1) as i64;
        let ny = l.units_y.max(1) as i64;
        let w = nx * u - c;
        let d = ny * u - c;
        let hc = (u - c) / 2;
        // Rama zewnętrzna = warga pojemnika (inset − luz gniazda), min. 0.2 mm.
        let pocket = foot.half.iter().map(|&h| (h + sc).min(hc - 200)).collect();
        let base = foot.height() + um(l.floor.max(pr.layer_height));
        let r = um(sys.corner_radius).clamp(0, (w.min(d) / 2 - 500).min(hc)).max(0);
        Self { nx, ny, u, c, hc, w, d, base, foot, pocket, r }
    }

    fn breaks(&self, len: i64, units: i64) -> Vec<i64> {
        let mut v = corner_breaks(len, self.r);
        for ux in 0..units {
            let cx = ux * self.u + self.hc;
            for (&h, &p) in self.foot.half.iter().zip(&self.pocket) {
                v.extend([cx - h, cx + h, cx - p, cx + p]);
            }
        }
        v
    }
}

impl ColumnSolid for LidSolid {
    fn breakpoints_x(&self) -> Vec<i64> {
        self.breaks(self.w, self.nx)
    }

    fn breakpoints_y(&self) -> Vec<i64> {
        self.breaks(self.d, self.ny)
    }

    fn column(&self, x: f64, y: f64, out: &mut Vec<(i64, i64)>) {
        let dx = unit_dist(x, self.u, self.c, self.hc, self.nx);
        let dy = unit_dist(y, self.u, self.c, self.hc, self.ny);
        let first = |v: &[i64], d: f64| v.iter().position(|&h| d < h as f64).unwrap_or(self.foot.steps);
        // Stopki od spodu (jak pojemnik).
        let zbot = self.foot.zs[first(&self.foot.half, dx).max(first(&self.foot.half, dy))];
        // Gniazda od góry (jak płyta bazowa).
        let j = first(&self.pocket, dx).max(first(&self.pocket, dy));
        out.push((zbot, self.base + self.foot.zs[j]));
    }
}

// ---------------------------------------------------------------------------

pub struct BuiltModel {
    pub mesh: Mesh,
    pub size: [f32; 3],
    pub volume_mm3: f64,
    pub foot_steps: usize,
    pub bin: Option<BinMetrics>,
    /// Szerokość żebra płyty na jej górze (mm).
    pub rib_top_width: Option<f32>,
    /// Ile modułów zmieści się na stole (x, y) — dla płyty.
    pub max_units_on_bed: Option<(u32, u32)>,
    /// Faktyczny promień zaokrąglenia narożników (mm).
    pub corner_radius: f32,
}

pub fn build(p: &Project) -> BuiltModel {
    match p.module {
        ModuleKind::Bin => {
            let (solid, mut metrics) = BinSolid::new(&p.system, &p.printer, &p.bin);
            metrics.cavity_ml = solid.cavity_mm3() / 1000.0;
            let (mut mesh, mut vol) = mesh_columns(&solid, solid.w, solid.d, solid.r);
            if solid.r > 0 {
                round_corners(&mut mesh, mm(solid.w), mm(solid.d), mm(solid.r));
                vol = mesh.signed_volume();
            }
            BuiltModel {
                corner_radius: mm(solid.r),
                size: [mm(solid.w), mm(solid.d), mm(solid.total_height())],
                volume_mm3: vol,
                foot_steps: solid.foot.steps,
                mesh,
                bin: Some(metrics),
                rib_top_width: None,
                max_units_on_bed: None,
            }
        }
        ModuleKind::Baseplate => {
            let solid = BaseplateSolid::new(&p.system, &p.printer, &p.baseplate);
            let (sx, sy, sz) = solid.size();
            let (mut mesh, mut vol) = mesh_columns(&solid, sx, sy, solid.r);
            if solid.r > 0 {
                round_corners(&mut mesh, mm(sx), mm(sy), mm(solid.r));
                vol = mesh.signed_volume();
            }
            let rib = solid.u - 2 * solid.pocket.last().copied().unwrap_or(0);
            let fit = |bed: f32| {
                (((bed - 2.0 * p.baseplate.margin) / p.system.pitch).floor()).max(0.0) as u32
            };
            BuiltModel {
                size: [mm(sx), mm(sy), mm(sz)],
                volume_mm3: vol,
                foot_steps: solid.foot.steps,
                mesh,
                bin: None,
                rib_top_width: Some(mm(rib)),
                max_units_on_bed: Some((fit(p.printer.bed_x), fit(p.printer.bed_y))),
                corner_radius: mm(solid.r),
            }
        }
        ModuleKind::Lid => {
            let solid = LidSolid::new(&p.system, &p.printer, &p.lid);
            let (mut mesh, mut vol) = mesh_columns(&solid, solid.w, solid.d, solid.r);
            if solid.r > 0 {
                round_corners(&mut mesh, mm(solid.w), mm(solid.d), mm(solid.r));
                vol = mesh.signed_volume();
            }
            let rib = 2 * (solid.u / 2 - solid.pocket.last().copied().unwrap_or(0));
            BuiltModel {
                size: [mm(solid.w), mm(solid.d), mm(solid.base + solid.foot.height())],
                volume_mm3: vol,
                foot_steps: solid.foot.steps,
                mesh,
                bin: None,
                rib_top_width: Some(mm(rib)),
                max_units_on_bed: None,
                corner_radius: mm(solid.r),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn check_watertight(m: &Mesh) {
        let key = |v: [f32; 3]| v.map(|x| (x as f64 * 1000.0).round() as i64);
        let mut edges: HashMap<([i64; 3], [i64; 3]), i32> = HashMap::new();
        for t in &m.tris {
            for k in 0..3 {
                let a = key(t[k]);
                let b = key(t[(k + 1) % 3]);
                assert_ne!(a, b, "zdegenerowana krawędź");
                *edges.entry((a, b)).or_default() += 1;
            }
        }
        for (&(a, b), &n) in &edges {
            let back = edges.get(&(b, a)).copied().unwrap_or(0);
            assert_eq!(n, back, "krawędź bez pary {a:?} -> {b:?}");
        }
    }

    fn check(p: &Project) {
        let m = build(p);
        assert!(!m.mesh.tris.is_empty());
        check_watertight(&m.mesh);
        assert!(is_watertight(&m.mesh));
        // Objętość analityczna = z siatki (przy zaokrągleniu vol liczona z siatki, więc
        // porównujemy z wersją bez zaokrąglenia: musi być mniejsza, ale niewiele).
        let mut sharp = p.clone();
        sharp.system.corner_radius = 0.0;
        let ms = build(&sharp);
        assert!(m.volume_mm3 > 0.0 && m.volume_mm3 <= ms.volume_mm3 + 1e-6);
        assert!(m.volume_mm3 > ms.volume_mm3 * 0.6);
        let m = ms;
        let sv = m.mesh.signed_volume();
        assert!(
            (sv - m.volume_mm3).abs() < 1e-3 * m.volume_mm3.max(1.0),
            "objętość siatki {sv} != {}",
            m.volume_mm3
        );
    }

    #[test]
    fn default_bin_is_watertight() {
        check(&Project::default());
    }

    #[test]
    fn bin_variants_are_watertight() {
        let mut p = Project::default();
        for (ux, uy, cx, cy, lip, dh) in [
            (1, 1, 1, 1, false, 1.0),
            (3, 2, 4, 2, true, 0.5),
            (1, 3, 1, 5, true, 1.0),
        ] {
            p.bin.units_x = ux;
            p.bin.units_y = uy;
            p.bin.compartments_x = cx;
            p.bin.compartments_y = cy;
            p.bin.stacking_lip = lip;
            p.bin.divider_height = dh;
            check(&p);
        }
    }

    #[test]
    fn rounded_radii_are_watertight() {
        let mut p = Project::default();
        for r in [0.5, 2.0, 7.5, 30.0] {
            p.system.corner_radius = r;
            p.module = ModuleKind::Bin;
            check(&p);
            p.module = ModuleKind::Baseplate;
            check(&p);
        }
    }

    #[test]
    fn lids_are_watertight() {
        let mut p = Project::default();
        p.module = ModuleKind::Lid;
        for (x, y, r) in [(2, 1, 4.0), (3, 3, 0.0), (1, 1, 2.0)] {
            p.lid.units_x = x;
            p.lid.units_y = y;
            p.system.corner_radius = r;
            check(&p);
        }
    }

    /// Sprawdza, czy stopka pojemnika 1×n postawionego na module `lower` (przesunięta o
    /// `off` w µm, na wysokości `z0`) nie wchodzi w materiał dolnego elementu — także po
    /// przesunięciu o (luz gniazda − 0.02 mm) w każdą stronę. To gwarantuje, że nic
    /// się nie ściska, a pojemnik ma luz ±luz_gniazda.
    fn assert_fits(lower: &dyn ColumnSolid, z0: i64, upper: &BinSolid, off: (i64, i64), slack: i64) {
        if let Some(e) = collision(lower, z0, upper, off, slack) {
            panic!("{e}");
        }
    }

    fn collision(lower: &dyn ColumnSolid, z0: i64, upper: &BinSolid, off: (i64, i64), slack: i64) -> Option<String> {
        let foot = &upper.foot;
        let mut a = Vec::new();
        let mut b = Vec::new();
        let step = 100; // 0.1 mm
        for layer in 0..foot.steps {
            let zm = (foot.zs[layer] + foot.zs[layer + 1]) / 2;
            let mut y = 50;
            while y < upper.d {
                let mut x = 50;
                while x < upper.w {
                    a.clear();
                    upper.column(x as f64, y as f64, &mut a);
                    if a.iter().any(|&(lo, hi)| lo < zm && zm < hi) {
                        for (sx, sy) in [(0, 0), (slack, 0), (-slack, 0), (0, slack), (0, -slack)] {
                            b.clear();
                            let (lx, ly) = (x + off.0 + sx, y + off.1 + sy);
                            lower.column(lx as f64, ly as f64, &mut b);
                            let z = z0 + zm;
                            if b.iter().any(|&(lo, hi)| lo < z && z < hi) {
                                return Some(format!(
                                    "kolizja: warstwa {layer}, punkt ({lx}, {ly}) µm, przesunięcie ({sx}, {sy})"
                                ));
                            }
                        }
                    }
                    x += step;
                }
                y += step;
            }
        }
        None
    }

    #[test]
    fn mixed_sizes_fit_without_squeezing() {
        let p = Project::default();
        let slack = um(p.system.socket_clearance) - 20;
        let small = |ux: u32, uy: u32| {
            let mut b = p.bin.clone();
            b.units_x = ux;
            b.units_y = uy;
            BinSolid::new(&p.system, &p.printer, &b).0
        };
        let u = um(p.system.pitch);

        // Pokrywa 3×2: pojemniki 1×1, 2×1 i 1×2 w różnych gniazdach.
        let lid = LidSolid::new(&p.system, &p.printer, &LidParams { units_x: 3, units_y: 2, floor: 1.2 });
        for (ux, uy, ox, oy) in [(1, 1, 0, 0), (1, 1, 1, 1), (1, 1, 2, 0), (2, 1, 1, 0), (1, 2, 2, 0)] {
            assert_fits(&lid, lid.base, &small(ux, uy), (ox * u, oy * u), slack);
        }

        // Warga pojemnika 2×1: dwa pojemniki 1×1 obok siebie.
        let (lower, _) = BinSolid::new(&p.system, &p.printer, &p.bin);
        assert_eq!(p.bin.units_x, 2);
        for ox in [0, 1] {
            assert_fits(&lower, lower.h, &small(1, 1), (ox * u, 0), slack);
        }

        // Płyta bazowa: współrzędne siatki przesunięte o margines + luz/2.
        let bp = BaseplateSolid::new(&p.system, &p.printer, &p.baseplate);
        let shift = bp.m + um(p.system.clearance) / 2;
        assert_fits(&bp, bp.fb, &small(2, 2), (shift + u, shift + 2 * u), slack);

        // Kontrola testu: przesunięcie o luz + 0.1 mm musi już kolidować (luz nie jest „za duży”).
        let too_far = um(p.system.socket_clearance) + 100;
        assert!(collision(&lid, lid.base, &small(1, 1), (u, u), too_far).is_some());
        assert!(collision(&lower, lower.h, &small(1, 1), (0, 0), too_far).is_some());
    }

    #[test]
    fn inner_dimensions_match_geometry() {
        let mut p = Project::default();
        p.bin.units_x = 3;
        p.bin.units_y = 2;
        p.bin.compartments_x = 4;
        p.bin.compartments_y = 2;
        let (solid, m) = BinSolid::new(&p.system, &p.printer, &p.bin);
        let (cw, cd) = m.compartment_size;
        // Komory + przegródki + ścianki = wymiar zewnętrzny (z dokładnością zaokrągleń µm).
        let sum_x = 4.0 * cw + 3.0 * p.bin.divider + 2.0 * p.bin.wall;
        assert!((sum_x - mm(solid.w)).abs() < 0.01, "{sum_x} vs {}", mm(solid.w));
        // Komora jest naprawdę pusta na całej szerokości: sondujemy tuż przy jej krawędziach.
        let mut b = Vec::new();
        let z = solid.floor_top + 500;
        for c in &m.compartment_centers {
            for (dx, dy) in [(0.0, 0.0), (cw / 2.0 - 0.01, 0.0), (-cw / 2.0 + 0.01, 0.0), (0.0, cd / 2.0 - 0.01)] {
                b.clear();
                solid.column(((c[0] + dx) * 1000.0) as f64, ((c[1] + dy) * 1000.0) as f64, &mut b);
                assert!(!b.iter().any(|&(lo, hi)| lo < z && z < hi), "materiał w komorze {c:?}");
            }
            // ...a 0.05 mm dalej jest już przegródka albo ścianka.
            b.clear();
            solid.column(((c[0] + cw / 2.0 + 0.05) * 1000.0) as f64, (c[1] * 1000.0) as f64, &mut b);
            assert!(b.iter().any(|&(lo, hi)| lo < z && z < hi));
        }
        // Bez przegródek, wargi i zaokrągleń pojemność = szer. × gł. × wys. wnętrza.
        p.bin.compartments_x = 1;
        p.bin.compartments_y = 1;
        p.bin.stacking_lip = false;
        p.system.corner_radius = 0.0;
        let (solid, m) = BinSolid::new(&p.system, &p.printer, &p.bin);
        let expect = m.inner_size.0 as f64 * m.inner_size.1 as f64 * m.inner_depth as f64 / 1000.0;
        assert!((solid.cavity_mm3() / 1000.0 - expect).abs() < 0.01);
    }

    /// Zaokrąglanie nie może odwrócić żadnego trójkąta (zakładki = „sufit” nad wnętrzem).
    fn assert_no_flips(solid: &dyn ColumnSolid, w: i64, d: i64, r: i64, what: &str) {
        let (mut mesh, _) = mesh_columns(solid, w, d, r);
        let before = mesh.clone();
        round_corners(&mut mesh, mm(w), mm(d), mm(r));
        let mut flips = 0;
        for (a, b) in before.tris.iter().zip(&mesh.tris) {
            let (na, nb) = (Mesh::normal(a), Mesh::normal(b));
            if na[0] * nb[0] + na[1] * nb[1] + na[2] * nb[2] < 0.5 {
                flips += 1;
            }
        }
        assert_eq!(flips, 0, "{what}: {flips} odwróconych trójkątów po zaokrągleniu");
    }

    #[test]
    fn rounding_does_not_fold_triangles() {
        let mut p = Project::default();
        for lip in [false, true] {
            for r in [1.0, 4.0, 10.0] {
                p.bin.stacking_lip = lip;
                p.system.corner_radius = r;
                let (s, _) = BinSolid::new(&p.system, &p.printer, &p.bin);
                assert_no_flips(&s, s.w, s.d, s.r, &format!("pojemnik warga={lip} R={r}"));
                let l = LidSolid::new(&p.system, &p.printer, &p.lid);
                assert_no_flips(&l, l.w, l.d, l.r, &format!("pokrywa R={r}"));
                let b = BaseplateSolid::new(&p.system, &p.printer, &p.baseplate);
                let (sx, sy, _) = b.size();
                assert_no_flips(&b, sx, sy, b.r, &format!("płyta R={r}"));
            }
        }
    }

    #[test]
    fn baseplates_are_watertight() {
        let mut p = Project::default();
        p.module = ModuleKind::Baseplate;
        check(&p);
        p.baseplate.floor = 1.0;
        p.baseplate.units_x = 2;
        p.baseplate.units_y = 3;
        check(&p);
        p.baseplate.margin = 0.0;
        check(&p);
    }
}
