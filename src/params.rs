//! Parametry projektu: drukarka, system siatki, pojemnik i płyta bazowa.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Material {
    Pla,
    Petg,
    Abs,
    Asa,
    Tpu,
}

impl Material {
    pub const ALL: [Material; 5] = [
        Material::Pla,
        Material::Petg,
        Material::Abs,
        Material::Asa,
        Material::Tpu,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Material::Pla => "PLA",
            Material::Petg => "PETG",
            Material::Abs => "ABS",
            Material::Asa => "ASA",
            Material::Tpu => "TPU 95A",
        }
    }

    /// Gęstość w g/cm³.
    pub fn density(self) -> f32 {
        match self {
            Material::Pla => 1.24,
            Material::Petg => 1.27,
            Material::Abs => 1.04,
            Material::Asa => 1.07,
            Material::Tpu => 1.21,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrinterParams {
    pub nozzle: f32,
    pub layer_height: f32,
    pub bed_x: f32,
    pub bed_y: f32,
    pub bed_z: f32,
    pub filament_diameter: f32,
    pub material: Material,
    /// Cena za kg w zł.
    pub price_per_kg: f32,
    /// Średni przepływ objętościowy (mm³/s) do szacowania czasu.
    pub flow_mm3_s: f32,
    pub filament_color: [u8; 3],
}

impl Default for PrinterParams {
    fn default() -> Self {
        Self {
            nozzle: 0.4,
            layer_height: 0.2,
            bed_x: 220.0,
            bed_y: 220.0,
            bed_z: 250.0,
            filament_diameter: 1.75,
            material: Material::Pla,
            price_per_kg: 80.0,
            flow_mm3_s: 9.0,
            filament_color: [232, 140, 30],
        }
    }
}

impl PrinterParams {
    /// Typowa szerokość ekstruzji (jak w PrusaSlicer/Orca: 1.125 × dysza).
    pub fn line_width(&self) -> f32 {
        self.nozzle * 1.125
    }

    /// Odstęp między sąsiednimi obrysami (model zaokrąglonej ekstruzji).
    pub fn perimeter_spacing(&self) -> f32 {
        let w = self.line_width();
        w - self.layer_height * (1.0 - std::f32::consts::FRAC_PI_4)
    }

    /// Ile obrysów zmieści się w ściance o danej grubości.
    pub fn perimeters_for(&self, thickness: f32) -> f32 {
        1.0 + (thickness - self.line_width()) / self.perimeter_spacing()
    }

    /// Grubość ścianki odpowiadająca dokładnie `n` obrysom.
    pub fn thickness_for(&self, n: u32) -> f32 {
        self.line_width() + (n.max(1) - 1) as f32 * self.perimeter_spacing()
    }

    pub fn snap_to_layer(&self, z: f32) -> f32 {
        ((z / self.layer_height).round().max(1.0)) * self.layer_height
    }
}

/// Wspólne parametry systemu modułowego — muszą być identyczne dla pojemników i płyt.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SystemParams {
    /// Raster siatki (mm).
    pub pitch: f32,
    /// Luz całkowity między sąsiednimi pojemnikami (mm).
    pub clearance: f32,
    /// Wysokość stopki / głębokość gniazda (mm).
    pub foot_height: f32,
    /// Wcięcie stopki na jej górze (mm) — nawis korpusu nad stopką.
    pub foot_inset: f32,
    /// Poziome fazowanie stopki (mm) — dodatkowe wcięcie u dołu.
    pub foot_chamfer: f32,
    /// Luz gniazda / wargi względem stopki (mm na stronę).
    pub socket_clearance: f32,
    /// Moduł wysokości (mm).
    pub height_unit: f32,
    /// Promień zaokrąglenia zewnętrznych narożników pojemnika (mm); 0 = ostre.
    /// Płyta bazowa dostaje promień współśrodkowy (R + margines + luz/2).
    pub corner_radius: f32,
}

impl Default for SystemParams {
    fn default() -> Self {
        Self {
            pitch: 42.0,
            clearance: 0.5,
            foot_height: 3.0,
            foot_inset: 1.0,
            foot_chamfer: 2.0,
            socket_clearance: 0.25,
            height_unit: 7.0,
            corner_radius: 4.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BinParams {
    pub units_x: u32,
    pub units_y: u32,
    pub height_units: u32,
    pub wall: f32,
    pub floor: f32,
    pub compartments_x: u32,
    pub compartments_y: u32,
    pub divider: f32,
    /// Wysokość przegródek jako ułamek wysokości ścianki (0.2–1.0).
    pub divider_height: f32,
    pub stacking_lip: bool,
}

impl Default for BinParams {
    fn default() -> Self {
        Self {
            units_x: 2,
            units_y: 1,
            height_units: 6,
            wall: 1.26,
            floor: 1.2,
            compartments_x: 3,
            compartments_y: 1,
            divider: 0.86,
            divider_height: 0.85,
            stacking_lip: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BaseplateParams {
    pub units_x: u32,
    pub units_y: u32,
    /// Grubość dna płyty; 0 = otwarta rama (oszczędność filamentu).
    pub floor: f32,
    /// Dodatkowy margines ramy na zewnątrz siatki (mm).
    pub margin: f32,
}

impl Default for BaseplateParams {
    fn default() -> Self {
        Self {
            units_x: 4,
            units_y: 4,
            floor: 0.0,
            margin: 2.0,
        }
    }
}

/// Pokrywa-siatka: od spodu stopki jak pojemnik, na górze gniazda jak płyta bazowa.
/// Kładziona na pojemniku N×M pozwala postawić na nim dowolny układ mniejszych pojemników.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LidParams {
    pub units_x: u32,
    pub units_y: u32,
    /// Grubość pełnego dna między stopkami a gniazdami (mm).
    pub floor: f32,
}

impl Default for LidParams {
    fn default() -> Self {
        Self {
            units_x: 2,
            units_y: 1,
            floor: 1.2,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModuleKind {
    Bin,
    Baseplate,
    Lid,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    pub module: ModuleKind,
    pub printer: PrinterParams,
    pub system: SystemParams,
    pub bin: BinParams,
    pub baseplate: BaseplateParams,
    pub lid: LidParams,
}

impl Default for Project {
    fn default() -> Self {
        Self {
            module: ModuleKind::Bin,
            printer: PrinterParams::default(),
            system: SystemParams::default(),
            bin: BinParams::default(),
            baseplate: BaseplateParams::default(),
            lid: LidParams::default(),
        }
    }
}

impl Project {
    /// Dopasowuje wymiary do dyszy i wysokości warstwy.
    pub fn snap_to_printer(&mut self) {
        let p = self.printer.clone();
        let snap_wall = |t: f32, min_lines: u32| {
            let n = p.perimeters_for(t).round().max(min_lines as f32) as u32;
            (p.thickness_for(n) * 100.0).round() / 100.0
        };
        self.bin.wall = snap_wall(self.bin.wall, 2);
        self.bin.divider = snap_wall(self.bin.divider, 1);
        self.bin.floor = p.snap_to_layer(self.bin.floor).max(3.0 * p.layer_height);
        if self.baseplate.floor > 0.0 {
            self.baseplate.floor = p.snap_to_layer(self.baseplate.floor);
        }
        self.lid.floor = p.snap_to_layer(self.lid.floor).max(3.0 * p.layer_height);
        self.system.foot_height = p.snap_to_layer(self.system.foot_height);
        self.system.height_unit = p.snap_to_layer(self.system.height_unit);
        for v in [&mut self.bin.wall, &mut self.bin.divider, &mut self.bin.floor] {
            *v = (*v * 1000.0).round() / 1000.0;
        }
    }

    pub fn file_stem(&self) -> String {
        match self.module {
            ModuleKind::Bin => format!(
                "pojemnik_{}x{}x{}u_{}x{}",
                self.bin.units_x,
                self.bin.units_y,
                self.bin.height_units,
                self.bin.compartments_x,
                self.bin.compartments_y
            ),
            ModuleKind::Baseplate => format!(
                "plyta_{}x{}{}",
                self.baseplate.units_x,
                self.baseplate.units_y,
                if self.baseplate.floor > 0.0 { "" } else { "_rama" }
            ),
            ModuleKind::Lid => format!("pokrywa_siatka_{}x{}", self.lid.units_x, self.lid.units_y),
        }
    }
}
