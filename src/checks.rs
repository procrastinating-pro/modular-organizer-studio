//! Kontrola wykonalności druku FDM i szacunki materiałowe.

use crate::geometry::BuiltModel;
use crate::params::{ModuleKind, Project};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Ok,
    Warn,
    Fail,
}

pub struct Check {
    pub level: Level,
    pub title: String,
    pub detail: String,
}

fn c(level: Level, title: impl Into<String>, detail: impl Into<String>) -> Check {
    Check {
        level,
        title: title.into(),
        detail: detail.into(),
    }
}

pub struct Estimate {
    pub volume_cm3: f64,
    pub mass_g: f64,
    pub filament_m: f64,
    pub time_s: f64,
    pub cost: f64,
    pub layers: u32,
}

pub fn estimate(p: &Project, m: &BuiltModel) -> Estimate {
    let pr = &p.printer;
    let vol = m.volume_mm3;
    let r = pr.filament_diameter as f64 / 2.0;
    let mass = vol / 1000.0 * pr.material.density() as f64;
    let layers = (m.size[2] / pr.layer_height).round() as u32;
    // Cienkościenne części drukują się praktycznie w 100% obrysami;
    // narzut 35% na ruchy jałowe i przyspieszenia + ~1.5 s na zmianę warstwy.
    let time = vol / pr.flow_mm3_s.max(0.5) as f64 * 1.35 + layers as f64 * 1.5;
    Estimate {
        volume_cm3: vol / 1000.0,
        mass_g: mass,
        filament_m: vol / (std::f64::consts::PI * r * r) / 1000.0,
        time_s: time,
        cost: mass / 1000.0 * pr.price_per_kg as f64,
        layers,
    }
}

fn layer_multiple(v: f32, layer: f32) -> (f32, bool) {
    let n = v / layer;
    (n, (n - n.round()).abs() < 0.02)
}

pub fn run(p: &Project, m: &BuiltModel) -> Vec<Check> {
    let pr = &p.printer;
    let sys = &p.system;
    let lw = pr.line_width();
    let mut out = Vec::new();

    // Mieści się na stole?
    let fits = |x: f32, y: f32| (x <= pr.bed_x && y <= pr.bed_y) || (y <= pr.bed_x && x <= pr.bed_y);
    if fits(m.size[0], m.size[1]) && m.size[2] <= pr.bed_z {
        out.push(c(
            Level::Ok,
            "Pole robocze",
            format!(
                "{:.1} × {:.1} × {:.1} mm mieści się na stole {:.0}×{:.0}",
                m.size[0], m.size[1], m.size[2], pr.bed_x, pr.bed_y
            ),
        ));
    } else {
        let mut d = format!(
            "{:.1} × {:.1} × {:.1} mm przekracza stół {:.0}×{:.0}×{:.0}",
            m.size[0], m.size[1], m.size[2], pr.bed_x, pr.bed_y, pr.bed_z
        );
        if let Some((ux, uy)) = m.max_units_on_bed {
            d += &format!(" — podziel na segmenty max {ux}×{uy} modułów");
        }
        out.push(c(Level::Fail, "Pole robocze", d));
    }

    // Szczelność siatki: każda krawędź ma parę w przeciwnym kierunku.
    if crate::geometry::is_watertight(&m.mesh) && m.mesh.signed_volume() > 0.0 {
        out.push(c(Level::Ok, "Siatka STL", "Szczelna (manifold), normalne na zewnątrz"));
    } else {
        out.push(c(Level::Fail, "Siatka STL", "Siatka nieszczelna — zgłoś parametry jako błąd"));
    }

    // Zaokrąglenie narożników.
    let r = m.corner_radius;
    if r > 0.0 {
        let detail = match p.module {
            ModuleKind::Bin => {
                let inner = r - p.bin.wall;
                if inner > 0.0 {
                    format!("R {r:.2} mm zewn., R {inner:.2} mm wewn. — stała grubość ścianki")
                } else {
                    format!("R {r:.2} mm zewn.; narożnik wewnętrzny ostry (R ≤ ścianka)")
                }
            }
            ModuleKind::Baseplate => format!("R {r:.2} mm — współśrodkowy z narożnikiem pojemnika"),
            ModuleKind::Lid => format!("R {r:.2} mm — jak pojemnik, gniazda narożne dopasowane"),
        };
        let lvl = if r + 1e-3 < sys.corner_radius && p.module == ModuleKind::Bin {
            Level::Warn
        } else {
            Level::Ok
        };
        out.push(c(lvl, "Zaokrąglenie", if lvl == Level::Warn {
            format!("{detail} (ograniczony z {:.2} mm przez wymiary)", sys.corner_radius)
        } else {
            detail
        }));
    }

    // Stopka / gniazda — wspólny profil.
    let (n, ok) = layer_multiple(sys.foot_height, pr.layer_height);
    out.push(c(
        if ok { Level::Ok } else { Level::Warn },
        "Schodki fazowania",
        if ok {
            format!("{} schodków = {} warstw po {:.2} mm", m.foot_steps, n.round(), pr.layer_height)
        } else {
            format!("Wys. stopki {:.2} mm ≠ wielokrotność warstwy ({n:.2}) — użyj DOPASUJ", sys.foot_height)
        },
    ));
    let angle = (sys.foot_chamfer / sys.foot_height.max(0.01)).atan().to_degrees();
    out.push(c(
        if angle <= 45.5 { Level::Ok } else if angle <= 55.0 { Level::Warn } else { Level::Fail },
        "Kąt nawisu fazy",
        format!("{angle:.0}° od pionu (bezpiecznie ≤ 45°)"),
    ));
    if sys.clearance < pr.nozzle * 0.5 {
        out.push(c(
            Level::Warn,
            "Luz siatki",
            format!("{:.2} mm — ciasno; zalecane ≥ {:.2} mm", sys.clearance, pr.nozzle * 0.5),
        ));
    }
    // Pasowanie: zalecany minimalny luz zależy od materiału (skurcz, „stopa słonia”, sprężystość).
    let rec = match pr.material {
        crate::params::Material::Pla => 0.20,
        crate::params::Material::Abs | crate::params::Material::Asa => 0.25,
        crate::params::Material::Petg => 0.30,
        crate::params::Material::Tpu => 0.35,
    };
    let sc = sys.socket_clearance;
    out.push(c(
        if sc + 1e-4 < rec * 0.75 {
            Level::Fail
        } else if sc + 1e-4 < rec {
            Level::Warn
        } else if sc > 0.6 {
            Level::Warn
        } else {
            Level::Ok
        },
        "Pasowanie",
        if sc > 0.6 {
            format!("Luz gniazda {sc:.2} mm/str. — pojemniki będą się chwiać")
        } else {
            format!(
                "Stopka–gniazdo {sc:.2} mm/str. (min. {rec:.2} dla {}), między pojemnikami {:.2} mm",
                pr.material.name(),
                sys.clearance
            )
        },
    ));

    match p.module {
        ModuleKind::Bin => {
            let b = &p.bin;
            let bm = m.bin.as_ref().unwrap();
            let n = pr.perimeters_for(b.wall);
            let (lvl, d) = if n < 1.8 {
                (Level::Fail, format!("{:.2} mm ≈ {n:.1} obrysu — za cienka", b.wall))
            } else if (n - n.round()).abs() > 0.2 {
                (
                    Level::Warn,
                    format!("{:.2} mm ≈ {n:.1} obrysu — niecałkowita liczba (gap fill)", b.wall),
                )
            } else {
                (Level::Ok, format!("{:.2} mm = {} obrysy × {lw:.2} mm", b.wall, n.round()))
            };
            out.push(c(lvl, "Ścianka", d));

            if bm.compartments.0 * bm.compartments.1 > 1 {
                let n = pr.perimeters_for(b.divider);
                out.push(c(
                    if n < 0.9 {
                        Level::Fail
                    } else if (n - n.round()).abs() > 0.2 {
                        Level::Warn
                    } else {
                        Level::Ok
                    },
                    "Przegródki",
                    format!("{:.2} mm ≈ {n:.1} obrysu", b.divider),
                ));
            }
            let (n, ok) = layer_multiple(b.floor, pr.layer_height);
            out.push(c(
                if n < 2.9 { Level::Warn } else if ok { Level::Ok } else { Level::Warn },
                "Dno",
                format!("{:.2} mm = {n:.1} warstw (min. 3 pełne)", b.floor),
            ));
            let (_, ok) = layer_multiple(sys.height_unit, pr.layer_height);
            if !ok {
                out.push(c(
                    Level::Warn,
                    "Moduł wysokości",
                    format!("{:.2} mm nie jest wielokrotnością warstwy", sys.height_unit),
                ));
            }
            let overhang = sys.foot_inset + sys.clearance / 2.0;
            out.push(c(
                if overhang <= 1.5 { Level::Ok } else if overhang <= 3.0 { Level::Warn } else { Level::Fail },
                "Nawis nad stopką",
                format!("{overhang:.2} mm poziomo (bez podpór do ~1.5 mm)"),
            ));
            if let (Some(top), Some(base)) = (bm.lip_top_width, bm.lip_base_width) {
                out.push(c(
                    if top >= lw { Level::Ok } else if top > 0.0 { Level::Warn } else { Level::Fail },
                    "Warga sztaplowania",
                    format!(
                        "dół {base:.2} / góra {top:.2} mm, {}",
                        if base > b.wall {
                            "podparta skosem 45°"
                        } else {
                            "na ściance"
                        }
                    ),
                ));
            }
            let (cw, cd) = bm.compartment_size;
            let min = cw.min(cd);
            out.push(c(
                if min >= 15.0 { Level::Ok } else { Level::Warn },
                "Przegrody",
                format!(
                    "{}×{} komór po {cw:.1} × {cd:.1} mm, głęb. {:.1} mm",
                    bm.compartments.0, bm.compartments.1, bm.inner_depth
                ),
            ));
            if bm.compartments.0 < b.compartments_x || bm.compartments.1 < b.compartments_y {
                out.push(c(Level::Warn, "Liczba komór", "Zredukowana — komory węższe niż 3 mm"));
            }
        }
        ModuleKind::Lid => {
            let rib = m.rib_top_width.unwrap_or(0.0);
            out.push(c(
                if rib >= lw * 1.5 { Level::Ok } else if rib >= lw { Level::Warn } else { Level::Fail },
                "Żebra gniazd",
                format!("{rib:.2} mm na górze (ścieżka {lw:.2} mm)"),
            ));
            let frame = sys.foot_inset - sys.socket_clearance;
            out.push(c(
                if frame >= lw { Level::Ok } else if frame > 0.0 { Level::Warn } else { Level::Fail },
                "Rama zewnętrzna",
                format!("{frame:.2} mm na górze — taka sama jak warga pojemnika"),
            ));
            let (n, ok) = layer_multiple(p.lid.floor, pr.layer_height);
            out.push(c(
                if ok && n >= 2.9 { Level::Ok } else { Level::Warn },
                "Dno pokrywy",
                format!("{:.2} mm = {n:.1} warstw — przenosi ciężar górnych pojemników", p.lid.floor),
            ));
            let overhang = sys.foot_inset + sys.clearance / 2.0;
            out.push(c(
                if overhang <= 1.5 { Level::Ok } else { Level::Warn },
                "Nawis nad stopką",
                format!("{overhang:.2} mm poziomo"),
            ));
            out.push(c(
                Level::Ok,
                "Zastosowanie",
                format!(
                    "Na pojemnik {0}×{1} z wargą → na górze dowolne pojemniki o łącznym rozmiarze do {0}×{1}",
                    p.lid.units_x, p.lid.units_y
                ),
            ));
        }
        ModuleKind::Baseplate => {
            let rib = m.rib_top_width.unwrap_or(0.0);
            out.push(c(
                if rib >= lw * 1.5 { Level::Ok } else if rib >= lw { Level::Warn } else { Level::Fail },
                "Żebra gniazd",
                format!("{rib:.2} mm na górze (ścieżka {lw:.2} mm)"),
            ));
            out.push(c(Level::Ok, "Gniazda", "Ścianki zwężają się ku górze — druk bez podpór"));
            if p.baseplate.floor <= 0.0 {
                out.push(c(Level::Ok, "Rama otwarta", "Bez dna — minimum filamentu, mocuj taśmą/klejem"));
            } else {
                let (n, ok) = layer_multiple(p.baseplate.floor, pr.layer_height);
                out.push(c(
                    if ok && n >= 2.9 { Level::Ok } else { Level::Warn },
                    "Dno płyty",
                    format!("{:.2} mm = {n:.1} warstw", p.baseplate.floor),
                ));
            }
        }
    }
    out
}
