//! Główne okno aplikacji.

use std::ops::RangeInclusive;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Layout, Margin, PointerButton, RichText, Sense,
    Stroke, pos2, vec2,
};
use eframe::{egui_glow, glow};

use crate::checks::{self, Check, Estimate, Level};
use crate::db;
use crate::geometry::{self, BuiltModel};
use crate::params::{Material, ModuleKind, Project};
use crate::render::{Camera, FrameUniforms, Viewport3D};
use crate::stl;
use crate::theme::{self, *};

const BED_PRESETS: [(&str, f32, f32, f32); 5] = [
    ("Mini 180×180", 180.0, 180.0, 180.0),
    ("Standard 220×220", 220.0, 220.0, 250.0),
    ("Średni 256×256", 256.0, 256.0, 256.0),
    ("Duży 300×300", 300.0, 300.0, 400.0),
    ("XL 350×350", 350.0, 350.0, 350.0),
];

pub struct StudioApp {
    project: Project,
    built: BuiltModel,
    built_for: Project,
    build_ms: f32,
    checks: Vec<Check>,
    est: Estimate,
    viewport: Option<Arc<Mutex<Viewport3D>>>,
    gl_error: Option<String>,
    camera: Camera,
    show_layers: bool,
    show_dims: bool,
    lines_key: Option<[u32; 4]>,
    status: (String, Color32),
    db_open: bool,
    save_dialog: bool,
    reset_camera: bool,
    save_name: String,
    db_records: Vec<db::Record>,
    db_error: Option<String>,
}

impl StudioApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::apply(&cc.egui_ctx);
        let (viewport, gl_error) = match cc.gl.as_ref() {
            Some(gl) => match Viewport3D::new(gl) {
                Ok(v) => (Some(Arc::new(Mutex::new(v))), None),
                Err(e) => (None, Some(e)),
            },
            None => (None, Some("Brak kontekstu OpenGL".to_owned())),
        };
        let project = Project::default();
        let t0 = Instant::now();
        let built = geometry::build(&project);
        let build_ms = t0.elapsed().as_secs_f32() * 1000.0;
        let checks = checks::run(&project, &built);
        let est = checks::estimate(&project, &built);
        if let Some(v) = &viewport {
            v.lock().unwrap().set_mesh(&built.mesh);
        }
        Self {
            camera: Camera::iso(built.size),
            built_for: project.clone(),
            project,
            built,
            build_ms,
            checks,
            est,
            viewport,
            gl_error,
            show_layers: true,
            show_dims: true,
            lines_key: None,
            status: ("SYSTEM GOTOWY".into(), OK),
            db_open: false,
            save_dialog: false,
            reset_camera: false,
            save_name: String::new(),
            db_records: Vec::new(),
            db_error: None,
        }
    }




    fn rebuild_if_needed(&mut self) {
        if self.project == self.built_for {
            return;
        }
        let module_changed = self.project.module != self.built_for.module;
        let t0 = Instant::now();
        self.built = geometry::build(&self.project);
        self.build_ms = t0.elapsed().as_secs_f32() * 1000.0;
        self.checks = checks::run(&self.project, &self.built);
        self.est = checks::estimate(&self.project, &self.built);
        if let Some(v) = &self.viewport {
            v.lock().unwrap().set_mesh(&self.built.mesh);
        }
        if module_changed || self.reset_camera {
            self.camera = Camera::iso(self.built.size);
            self.reset_camera = false;
        }
        self.built_for = self.project.clone();
    }

    fn fits_bed(&self) -> bool {
        !self
            .checks
            .iter()
            .any(|c| c.title == "Pole robocze" && c.level == Level::Fail)
    }

    fn update_bed_lines(&mut self) {
        let pr = &self.project.printer;
        let fit = self.fits_bed();
        let key = [pr.bed_x.to_bits(), pr.bed_y.to_bits(), fit as u32, 0];
        if self.lines_key == Some(key) {
            return;
        }
        self.lines_key = Some(key);
        let (hx, hy) = (pr.bed_x / 2.0, pr.bed_y / 2.0);
        let mut lines = Vec::new();
        let minor = [0.15, 0.16, 0.18];
        let major = [0.24, 0.26, 0.29];
        let mut x = 0.0;
        while x <= hx {
            for s in [-1.0, 1.0] {
                let c = if (x as i32) % 50 == 0 { major } else { minor };
                lines.push(([s * x, -hy, 0.0], [s * x, hy, 0.0], c));
            }
            x += 10.0;
        }
        let mut y = 0.0;
        while y <= hy {
            for s in [-1.0, 1.0] {
                let c = if (y as i32) % 50 == 0 { major } else { minor };
                lines.push(([-hx, s * y, 0.0], [hx, s * y, 0.0], c));
            }
            y += 10.0;
        }
        let edge = if fit { [1.0, 0.69, 0.0] } else { [0.94, 0.27, 0.22] };
        let corners = [[-hx, -hy], [hx, -hy], [hx, hy], [-hx, hy]];
        for i in 0..4 {
            let a = corners[i];
            let b = corners[(i + 1) % 4];
            lines.push(([a[0], a[1], 0.02], [b[0], b[1], 0.02], edge));
        }
        let o = [-hx, -hy, 0.05];
        lines.push((o, [o[0] + 25.0, o[1], o[2]], [0.94, 0.3, 0.25]));
        lines.push((o, [o[0], o[1] + 25.0, o[2]], [0.36, 0.84, 0.36]));
        lines.push((o, [o[0], o[1], o[2] + 25.0], [0.31, 0.6, 0.95]));
        if let Some(v) = &self.viewport {
            v.lock().unwrap().set_lines(&lines);
        }
    }

    // -----------------------------------------------------------------------
    // Pliki

    fn export_stl(&mut self) {
        let name = self.project.file_stem();
        let Some(path) = rfd::FileDialog::new()
            .set_title("Eksport STL")
            .set_file_name(format!("{name}.stl"))
            .add_filter("STL", &["stl"])
            .save_file()
        else {
            return;
        };
        match stl::write_binary(&self.built.mesh, &path, &name) {
            Ok(()) => {
                self.status = (
                    format!(
                        "WYEKSPORTOWANO {} ({} trójkątów)",
                        path.display(),
                        self.built.mesh.tris.len()
                    ),
                    OK,
                )
            }
            Err(e) => self.status = (format!("BŁĄD ZAPISU STL: {e}"), FAIL),
        }
    }

    fn save_project(&mut self) {
        self.save_dialog = true;
    }

    /// Najważniejsze dane do rozpoznania projektu — w kolejności `db::SUMMARY`.
    fn summary(&self) -> Vec<String> {
        let s = self.built.size;
        let dims = format!("{:.1} x {:.1} x {:.1}", s[0], s[1], s[2]);
        let (modul, moduly, komory, komora) = match self.project.module {
            ModuleKind::Bin => {
                let b = &self.project.bin;
                let m = self.built.bin.as_ref().unwrap();
                (
                    "pojemnik",
                    format!("{}x{}x{}U", b.units_x, b.units_y, b.height_units),
                    format!("{}x{}", m.compartments.0, m.compartments.1),
                    format!(
                        "{:.1} x {:.1} gl. {:.1}",
                        m.compartment_size.0, m.compartment_size.1, m.inner_depth
                    ),
                )
            }
            ModuleKind::Baseplate => {
                let b = &self.project.baseplate;
                (
                    if b.floor > 0.0 { "plyta" } else { "plyta (rama)" },
                    format!("{}x{}", b.units_x, b.units_y),
                    "-".into(),
                    "-".into(),
                )
            }
            ModuleKind::Lid => {
                let l = &self.project.lid;
                (
                    "pokrywa-siatka",
                    format!("{}x{}", l.units_x, l.units_y),
                    format!("{}x{} gniazd", l.units_x, l.units_y),
                    "-".into(),
                )
            }
        };
        vec![
            modul.into(),
            dims,
            moduly,
            komory,
            komora,
            format!("{:.2}", self.built.corner_radius),
            format!("{:.1}", self.est.mass_g),
            fmt_time(self.est.time_s),
            self.project.printer.material.name().into(),
        ]
    }

    fn save_dialog_ui(&mut self, ctx: &egui::Context) {
        if !self.save_dialog {
            return;
        }
        let mut save = false;
        let mut cancel = false;
        let summary = self.summary();
        let modal = egui::Modal::new(egui::Id::unique("save_dialog"))
            .frame(
                egui::Frame::new()
                    .fill(BG_PLATE)
                    .stroke(Stroke::new(1.0, AMBER_DIM))
                    .inner_margin(Margin::same(18)),
            )
            .show(ctx, |ui| {
                ui.set_width(440.0);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(4.0, 16.0), Sense::hover());
                    ui.painter().rect_filled(r, 0.0, AMBER);
                    ui.label(RichText::new("ZAPIS DO BAZY").font(mono(14.0)).color(TEXT).strong());
                });
                ui.label(dim(db::path().display().to_string()));
                ui.add_space(10.0);
                ui.label(dim("NAZWA — DO CZEGO JEST TEN ORGANIZER?"));
                let te = ui.add(
                    egui::TextEdit::singleline(&mut self.save_name)
                        .hint_text("np. Śrubki M3 – szuflada warsztat")
                        .font(mono(14.0))
                        .char_limit(80)
                        .desired_width(f32::INFINITY),
                );
                if !te.has_focus() && !te.lost_focus() {
                    te.request_focus();
                }
                let enter = te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.add_space(10.0);
                ui.label(dim("ZAPISANE DANE ROZPOZNAWCZE"));
                egui::Frame::new()
                    .fill(BG_DEEP)
                    .stroke(Stroke::new(1.0, Color32::from_rgb(46, 50, 56)))
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::Grid::new("save_sum").num_columns(2).spacing([16.0, 3.0]).show(ui, |ui| {
                            for (k, v) in db::SUMMARY.iter().zip(&summary) {
                                ui.label(dim(k.to_uppercase()));
                                ui.label(value(v));
                                ui.end_row();
                            }
                        });
                    });
                ui.add_space(12.0);
                let name_ok = !self.save_name.trim().is_empty();
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(name_ok, |ui| {
                        if primary_button(ui, "ZAPISZ", 140.0).clicked() {
                            save = true;
                        }
                    });
                    if ui
                        .add(egui::Button::new(RichText::new("ANULUJ").font(mono(12.5))).min_size(vec2(100.0, 34.0)))
                        .clicked()
                    {
                        cancel = true;
                    }
                    if !name_ok {
                        ui.label(RichText::new("PODAJ NAZWĘ").font(mono(11.0)).color(WARN));
                    }
                });
                if enter && name_ok {
                    save = true;
                }
            });
        if modal.should_close() {
            cancel = true;
        }
        if save {
            let name = self.save_name.trim().to_owned();
            self.status = match db::append(&self.project, &name, summary) {
                Ok(id) => {
                    if self.db_open {
                        self.reload_db();
                    }
                    self.save_name.clear();
                    self.save_dialog = false;
                    (format!("ZAPISANO #{id} „{name}” → {}", db::path().display()), OK)
                }
                Err(e) => (format!("BŁĄD ZAPISU BAZY: {e}"), FAIL),
            };
        } else if cancel {
            self.save_dialog = false;
        }
    }

    fn reload_db(&mut self) {
        match db::load() {
            Ok(r) => {
                self.db_records = r;
                self.db_error = None;
            }
            Err(e) => self.db_error = Some(e),
        }
    }

    fn open_project(&mut self) {
        self.reload_db();
        self.db_open = true;
    }

    fn db_window(&mut self, ctx: &egui::Context) {
        if !self.db_open {
            return;
        }
        let mut open = true;
        let mut load: Option<Project> = None;
        let mut delete: Option<u32> = None;
        egui::Window::new(RichText::new("BAZA PROJEKTÓW").font(mono(13.0)).color(AMBER))
            .open(&mut open)
            .default_size([900.0, 420.0])
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(dim(db::path().display().to_string()));
                ui.add_space(4.0);
                if let Some(e) = &self.db_error {
                    ui.colored_label(FAIL, format!("Błąd odczytu: {e}"));
                }
                if self.db_records.is_empty() && self.db_error.is_none() {
                    ui.label(dim("BAZA PUSTA — UŻYJ „ZAPISZ”, ABY DODAĆ PROJEKT."));
                }
                egui::ScrollArea::vertical().show(ui, |ui| {
                    egui::Grid::new("db").num_columns(9).striped(true).spacing([14.0, 6.0]).show(ui, |ui| {
                        for h in ["#", "NAZWA", "TYP", "WYMIARY [mm]", "MODUŁY", "KOMORY", "MASA", "ZAPISANO (UTC)", ""] {
                            ui.label(dim(h));
                        }
                        ui.label("");
                        ui.end_row();
                        for r in self.db_records.iter().rev() {
                            ui.label(value(r.id.to_string()));
                            ui.label(RichText::new(&r.name).font(mono(13.0)).color(AMBER).strong())
                                .on_hover_text(format!(
                                    "Komora: {}\nZaokrąglenie: {} mm\nCzas druku: {}\nMateriał: {}",
                                    r.summary("komora_mm"),
                                    r.summary("zaokraglenie_mm"),
                                    r.summary("czas_druku"),
                                    r.summary("material")
                                ));
                            ui.label(value(r.summary("modul")));
                            ui.label(value(r.summary("wymiary_mm")));
                            ui.label(value(r.summary("moduly")));
                            ui.label(value(r.summary("komory")));
                            let m = r.summary("masa_g");
                            ui.label(value(if m.is_empty() { String::new() } else { format!("{m} g") }));
                            ui.label(dim(&r.saved));
                            if ui.button(RichText::new("WCZYTAJ").font(mono(11.5)).color(AMBER)).clicked() {
                                load = Some(r.project.clone());
                            }
                            if ui.button(RichText::new("USUŃ").font(mono(11.5)).color(FAIL)).clicked() {
                                delete = Some(r.id);
                            }
                            ui.end_row();
                        }
                    });
                });
            });
        if let Some(p) = load {
            self.project = p;
            self.reset_camera = true;
            self.built_for.system.pitch = -1.0; // wymusza przebudowę
            self.status = (format!("WCZYTANO {}", self.project.file_stem()), OK);
            open = false;
        }
        if let Some(id) = delete {
            self.status = match db::delete(id) {
                Ok(()) => (format!("USUNIĘTO REKORD #{id}"), OK),
                Err(e) => (format!("BŁĄD USUWANIA: {e}"), FAIL),
            };
            self.reload_db();
        }
        self.db_open = open;
    }

    // -----------------------------------------------------------------------
    // Panele

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let full = ui.max_rect();
        let stripe = egui::Rect::from_min_size(full.min, vec2(full.width(), 6.0));
        hazard_stripes(ui.painter(), stripe, 10.0, AMBER);
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            // Logo
            let (r, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
            let p = ui.painter();
            p.rect_filled(r, 2.0, AMBER);
            p.rect_stroke(r.shrink(3.0), 0.0, Stroke::new(1.0, Color32::from_rgb(20, 20, 20)), egui::StrokeKind::Inside);
            p.text(r.center(), Align2::CENTER_CENTER, "MOS", mono(15.0), Color32::from_rgb(16, 16, 16));
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.add_space(1.0);
                ui.label(RichText::new("MODULAR ORGANIZER STUDIO").font(mono(19.0)).color(TEXT).strong());
                ui.label(dim("PARAMETRYCZNY SYSTEM ORGANIZERÓW // DRUK FDM 3D // v0.1"));
            });
            ui.add_space(24.0);

            for (kind, code, label) in [
                (ModuleKind::Bin, "01", "POJEMNIK"),
                (ModuleKind::Baseplate, "02", "PŁYTA BAZOWA"),
                (ModuleKind::Lid, "03", "POKRYWA-SIATKA"),
            ] {
                let sel = self.project.module == kind;
                let text = RichText::new(format!("{code} │ {label}"))
                    .font(mono(13.0))
                    .color(if sel { Color32::from_rgb(16, 16, 16) } else { TEXT_DIM });
                let b = egui::Button::new(text)
                    .fill(if sel { AMBER } else { BG_WIDGET })
                    .stroke(Stroke::new(1.0, if sel { AMBER } else { STEEL }))
                    .corner_radius(CornerRadius::same(1))
                    .min_size(vec2(150.0, 32.0));
                if ui.add(b).clicked() {
                    self.project.module = kind;
                }
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(12.0);
                if primary_button(ui, "⬇ EKSPORT STL", 150.0).clicked() {
                    self.export_stl();
                }
                let small = |t: &str| {
                    egui::Button::new(RichText::new(t).font(mono(12.5))).min_size(vec2(0.0, 34.0))
                };
                if ui.add(small("ZAPISZ")).on_hover_text(format!("Nadaj nazwę i dopisz projekt do bazy {}", db::FILE_NAME)).clicked() {
                    self.save_project();
                }
                if ui.add(small("OTWÓRZ")).on_hover_text("Wczytaj projekt z bazy CSV").clicked() {
                    self.open_project();
                }
                if ui.add(small("RESET")).on_hover_text("Przywróć ustawienia domyślne").clicked() {
                    let printer = self.project.printer.clone();
                    let module = self.project.module;
                    self.project = Project { module, printer, ..Project::default() };
                }
            });
        });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            ui.add_space(8.0);
            lamp(ui, self.status.1);
            ui.label(RichText::new(&self.status.0).font(mono(11.0)).color(self.status.1));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(8.0);
                ui.label(dim("MOS // FDM FABRICATION SUITE"));
                ui.separator();
                let fails = self.checks.iter().filter(|c| c.level == Level::Fail).count();
                let warns = self.checks.iter().filter(|c| c.level == Level::Warn).count();
                ui.label(RichText::new(format!("FAIL {fails}")).font(mono(11.0)).color(if fails > 0 { FAIL } else { TEXT_DIM }));
                ui.label(RichText::new(format!("WARN {warns}")).font(mono(11.0)).color(if warns > 0 { WARN } else { TEXT_DIM }));
                ui.separator();
                ui.label(dim(format!("GEN {:.1} ms", self.build_ms)));
                ui.separator();
                ui.label(dim(format!("TRI {}", fmt_int(self.built.mesh.tris.len()))));
            });
        });
    }

    fn params_panel(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(10.0);
            let p = &mut self.project;
            match p.module {
                ModuleKind::Bin => {
                    let b = &mut p.bin;
                    section(ui, "A1", "GEOMETRIA POJEMNIKA", |ui| {
                        grid(ui, "bin_geo", |ui| {
                            row_u32(ui, "MODUŁY X", "Szerokość w modułach siatki", &mut b.units_x, 1..=8);
                            row_u32(ui, "MODUŁY Y", "Głębokość w modułach siatki", &mut b.units_y, 1..=8);
                            row_u32(ui, "WYSOKOŚĆ [U]", "Wysokość w modułach wysokości", &mut b.height_units, 1..=20);
                            row_f32(ui, "ŚCIANKA", "Grubość ścianki zewnętrznej", &mut b.wall, 0.4..=5.0, 0.01, " mm", 2);
                            row_f32(ui, "DNO", "Grubość dna nad stopką", &mut b.floor, 0.2..=6.0, 0.01, " mm", 2);
                        });
                    });
                    section(ui, "A2", "PRZEGRODY", |ui| {
                        grid(ui, "bin_div", |ui| {
                            row_u32(ui, "KOMORY X", "Liczba komór wzdłuż X", &mut b.compartments_x, 1..=12);
                            row_u32(ui, "KOMORY Y", "Liczba komór wzdłuż Y", &mut b.compartments_y, 1..=12);
                            row_f32(ui, "GRUBOŚĆ", "Grubość przegródki", &mut b.divider, 0.4..=4.0, 0.01, " mm", 2);
                            let mut pct = b.divider_height * 100.0;
                            ui.label(dim("WYSOKOŚĆ")).on_hover_text("Niższe przegródki ułatwiają wyjmowanie drobiazgów");
                            if ui.add(egui::Slider::new(&mut pct, 20.0..=100.0).suffix(" %").step_by(5.0)).changed() {
                                b.divider_height = pct / 100.0;
                            }
                            ui.end_row();
                        });
                    });
                    section(ui, "A3", "SZTAPLOWANIE", |ui| {
                        ui.checkbox(&mut b.stacking_lip, RichText::new("Warga do piętrowania").font(mono(12.5)));
                        ui.label(dim("Górna krawędź przyjmuje stopkę pojemnika\nwyżej; podparta schodkami 45° od środka."));
                        if b.stacking_lip && b.units_x * b.units_y > 1 {
                            ui.add_space(4.0);
                            ui.label(RichText::new(format!(
                                "Na wardze stoi pojemnik {0}×{1} lub kilka mniejszych w jednym\nrzędzie. Dowolny układ (np. 4× 1×1): połóż\nPOKRYWĘ-SIATKĘ {0}×{1} (moduł 03).",
                                b.units_x, b.units_y
                            )).font(mono(10.5)).color(CYAN));
                        }
                    });
                }
                ModuleKind::Lid => {
                    let l = &mut p.lid;
                    section(ui, "C1", "POKRYWA-SIATKA", |ui| {
                        grid(ui, "lid", |ui| {
                            row_u32(ui, "MODUŁY X", "Jak pojemnik, na którym leży", &mut l.units_x, 1..=8);
                            row_u32(ui, "MODUŁY Y", "Jak pojemnik, na którym leży", &mut l.units_y, 1..=8);
                            row_f32(ui, "DNO", "Pełne dno — przenosi ciężar i zamyka pojemnik", &mut l.floor, 0.4..=5.0, 0.01, " mm", 2);
                        });
                        ui.add_space(4.0);
                        ui.label(dim(
                            "Spód: stopki jak pojemnik (wchodzi w wargę).\n\
                             Góra: gniazda jak płyta bazowa.\n\
                             Połóż na dużym pojemniku z wargą, a na\n\
                             górze ustaw dowolne mniejsze pojemniki,\n\
                             np. 4× 1×1 na pojemniku 2×2.",
                        ));
                    });
                }
                ModuleKind::Baseplate => {
                    let fit = self.built.max_units_on_bed;
                    let bp = &mut p.baseplate;
                    section(ui, "B1", "PŁYTA BAZOWA", |ui| {
                        grid(ui, "bp", |ui| {
                            row_u32(ui, "MODUŁY X", "Liczba gniazd wzdłuż X", &mut bp.units_x, 1..=12);
                            row_u32(ui, "MODUŁY Y", "Liczba gniazd wzdłuż Y", &mut bp.units_y, 1..=12);
                            row_f32(ui, "DNO", "0 = otwarta rama (bez dna)", &mut bp.floor, 0.0..=5.0, 0.01, " mm", 2);
                            row_f32(ui, "MARGINES", "Dodatkowa rama na zewnątrz siatki", &mut bp.margin, 0.0..=15.0, 0.05, " mm", 2);
                        });
                        if let Some((x, y)) = fit {
                            ui.add_space(4.0);
                            ui.label(dim(format!("MAKS. NA STÓŁ: {x} × {y} MODUŁÓW")));
                        }
                    });
                }
            }

            section(ui, "S1", "SYSTEM SIATKI", |ui| {
                let sys = &mut p.system;
                grid(ui, "sys", |ui| {
                    row_f32(ui, "RASTER", "Rozstaw siatki — wspólny dla płyt i pojemników", &mut sys.pitch, 20.0..=100.0, 0.1, " mm", 1);
                    row_f32(ui, "LUZ SIATKI", "Luz między sąsiednimi pojemnikami (łącznie)", &mut sys.clearance, 0.0..=2.0, 0.01, " mm", 2);
                    row_f32(ui, "MODUŁ WYS.", "Jednostka wysokości pojemnika", &mut sys.height_unit, 3.0..=20.0, 0.1, " mm", 2);
                    row_f32(ui, "STOPKA H", "Wysokość stopki = głębokość gniazda", &mut sys.foot_height, 1.0..=8.0, 0.01, " mm", 2);
                    row_f32(ui, "WCIĘCIE", "Wcięcie stopki na górze (nawis korpusu)", &mut sys.foot_inset, 0.2..=4.0, 0.01, " mm", 2);
                    row_f32(ui, "FAZA", "Dodatkowe wcięcie stopki u dołu (samocentrowanie)", &mut sys.foot_chamfer, 0.0..=6.0, 0.01, " mm", 2);
                    row_f32(ui, "LUZ GNIAZDA", "Luz stopki w gnieździe / wardze, na stronę", &mut sys.socket_clearance, 0.0..=1.0, 0.01, " mm", 2);
                    row_f32(ui, "ZAOKRĄGLENIE", "Promień narożników pojemnika (0 = ostre). Stopki, warga i płyta dostają promienie współśrodkowe", &mut sys.corner_radius, 0.0..=20.0, 0.05, " mm", 2);
                });
                ui.label(dim("Zmiana systemu wymaga wydruku nowych\npłyt i pojemników — zachowaj spójność."));
            });

            section(ui, "P1", "DRUKARKA I MATERIAŁ", |ui| {
                let pr = &mut p.printer;
                grid(ui, "printer", |ui| {
                    row_f32(ui, "DYSZA", "Średnica dyszy", &mut pr.nozzle, 0.2..=1.2, 0.01, " mm", 2);
                    row_f32(ui, "WARSTWA", "Wysokość warstwy — schodki fazowań = 1 warstwa", &mut pr.layer_height, 0.05..=0.6, 0.005, " mm", 3);
                    ui.label(dim("STÓŁ"));
                    let cur = BED_PRESETS
                        .iter()
                        .find(|b| b.1 == pr.bed_x && b.2 == pr.bed_y && b.3 == pr.bed_z)
                        .map(|b| b.0)
                        .unwrap_or("Własny");
                    egui::ComboBox::from_id_salt("bed")
                        .selected_text(cur)
                        .width(150.0)
                        .show_ui(ui, |ui| {
                            for b in BED_PRESETS {
                                if ui.selectable_label(cur == b.0, b.0).clicked() {
                                    (pr.bed_x, pr.bed_y, pr.bed_z) = (b.1, b.2, b.3);
                                }
                            }
                        });
                    ui.end_row();
                    row_f32(ui, "STÓŁ X", "", &mut pr.bed_x, 50.0..=1000.0, 1.0, " mm", 0);
                    row_f32(ui, "STÓŁ Y", "", &mut pr.bed_y, 50.0..=1000.0, 1.0, " mm", 0);
                    row_f32(ui, "STÓŁ Z", "", &mut pr.bed_z, 50.0..=1000.0, 1.0, " mm", 0);
                    ui.label(dim("MATERIAŁ"));
                    egui::ComboBox::from_id_salt("mat")
                        .selected_text(format!("{}  ({:.2} g/cm³)", pr.material.name(), pr.material.density()))
                        .width(150.0)
                        .show_ui(ui, |ui| {
                            for m in Material::ALL {
                                ui.selectable_value(&mut pr.material, m, m.name());
                            }
                        });
                    ui.end_row();
                    row_f32(ui, "FILAMENT Ø", "Średnica filamentu", &mut pr.filament_diameter, 1.0..=3.0, 0.01, " mm", 2);
                    row_f32(ui, "CENA", "Cena szpuli za kg", &mut pr.price_per_kg, 0.0..=1000.0, 0.5, " zł/kg", 0);
                    row_f32(ui, "PRZEPŁYW", "Średni przepływ objętościowy do szacowania czasu", &mut pr.flow_mm3_s, 1.0..=60.0, 0.1, " mm³/s", 1);
                    ui.label(dim("KOLOR"));
                    ui.color_edit_button_srgb(&mut pr.filament_color);
                    ui.end_row();
                });
                ui.add_space(6.0);
                let w = ui.available_width();
                let b = egui::Button::new(RichText::new("⚙ DOPASUJ DO DYSZY I WARSTWY").font(mono(12.5)).color(AMBER))
                    .stroke(Stroke::new(1.0, AMBER_DIM))
                    .min_size(vec2(w, 30.0));
                if ui
                    .add(b)
                    .on_hover_text("Ścianki = całkowita liczba obrysów, wysokości = wielokrotność warstwy")
                    .clicked()
                {
                    p.snap_to_printer();
                    self.status = ("WYMIARY DOPASOWANE DO DYSZY I WARSTWY".into(), OK);
                }
                ui.label(dim(format!(
                    "ŚCIEŻKA {:.3} mm  │  ODSTĘP OBRYSÓW {:.3} mm",
                    p.printer.line_width(),
                    p.printer.perimeter_spacing()
                )));
            });
        });
    }

    fn report_panel(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(10.0);
            let e = &self.est;
            let s = self.built.size;
            section(ui, "R1", "RAPORT PRODUKCYJNY", |ui| {
                ui.horizontal(|ui| {
                    big_stat(ui, "MASA", &format!("{:.1}", e.mass_g), "g", AMBER);
                    big_stat(ui, "CZAS ~", &fmt_time(e.time_s), "", CYAN);
                });
                ui.add_space(6.0);
                egui::Grid::new("stats").num_columns(2).spacing([12.0, 4.0]).striped(true).show(ui, |ui| {
                    let mut row = |k: &str, v: String| {
                        ui.label(dim(k));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(value(v)));
                        ui.end_row();
                    };
                    row("WYMIARY", format!("{:.1}×{:.1}×{:.1}", s[0], s[1], s[2]));
                    row("OBJĘTOŚĆ", format!("{:.2} cm³", e.volume_cm3));
                    row("FILAMENT", format!("{:.2} m", e.filament_m));
                    row("KOSZT", format!("{:.2} zł", e.cost));
                    row("WARSTWY", format!("{}", e.layers));
                    row("MATERIAŁ", self.project.printer.material.name().to_owned());
                    row("SCHODKI STOPKI", format!("{} × {:.2} mm", self.built.foot_steps, self.project.printer.layer_height));
                    row("TRÓJKĄTY", fmt_int(self.built.mesh.tris.len()));
                });
                ui.add_space(4.0);
                ui.label(dim("Szacunek dla wydruku pełnego (cienkie\nścianki = same obrysy)."));
            });

            section(ui, "R2", "KONTROLA FDM", |ui| {
                let mut sorted: Vec<&Check> = self.checks.iter().collect();
                sorted.sort_by(|a, b| b.level.cmp(&a.level));
                for c in sorted {
                    let col = match c.level {
                        Level::Ok => OK,
                        Level::Warn => WARN,
                        Level::Fail => FAIL,
                    };
                    ui.horizontal_top(|ui| {
                        ui.add_space(0.0);
                        lamp(ui, col);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.label(RichText::new(c.title.to_uppercase()).font(mono(11.5)).color(col));
                            ui.add(egui::Label::new(RichText::new(&c.detail).size(12.0).color(TEXT)).wrap());
                        });
                    });
                    ui.add_space(3.0);
                }
            });

            section(ui, "R3", "WYJŚCIE", |ui| {
                ui.label(dim("PLIK"));
                ui.label(value(format!("{}.stl", self.project.file_stem())));
                ui.add_space(6.0);
                let w = ui.available_width();
                if primary_button(ui, "⬇ EKSPORT STL", w).clicked() {
                    self.export_stl();
                }
                ui.add_space(4.0);
                ui.label(dim("Binarny STL, jednostki: mm, Z w górę.\nPołóż dnem na stół — bez podpór."));
            });
        });
    }

    fn viewport_panel(&mut self, ui: &mut egui::Ui) {
        let rect = ui.available_rect_before_wrap();
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        let painter = ui.painter_at(rect);

        // Sterowanie kamerą.
        let d = resp.drag_delta();
        if resp.dragged_by(PointerButton::Primary) {
            self.camera.yaw -= d.x * 0.008;
            self.camera.pitch = (self.camera.pitch + d.y * 0.008).clamp(-1.45, 1.45);
        } else if resp.dragged_by(PointerButton::Secondary) || resp.dragged_by(PointerButton::Middle) {
            self.camera.pan(d.x, d.y);
        }
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                self.camera.distance = (self.camera.distance * (-scroll * 0.002).exp()).clamp(10.0, 3000.0);
            }
        }
        if resp.double_clicked() {
            self.camera = Camera::iso(self.built.size);
        }

        // Tło z winietą.
        painter.rect_filled(rect, 0.0, BG_DEEP);
        let s = self.built.size;
        let offset = [-s[0] / 2.0, -s[1] / 2.0, 0.0];

        if let Some(vp) = self.viewport.clone() {
            self.update_bed_lines();
            let c = self.project.printer.filament_color;
            let u = FrameUniforms {
                view_proj: self.camera.view_proj(rect.width() / rect.height().max(1.0)),
                eye: self.camera.eye(),
                color: [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0],
                layer_height: self.project.printer.layer_height,
                show_layers: self.show_layers,
                model_offset: offset,
            };
            let cb = egui::PaintCallback {
                rect,
                callback: Arc::new(egui_glow::CallbackFn::new(move |_info, painter| {
                    vp.lock().unwrap().paint(painter.gl(), &u);
                })),
            };
            painter.add(cb);
        } else {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                format!("PODGLĄD 3D NIEDOSTĘPNY\n{}", self.gl_error.as_deref().unwrap_or("")),
                mono(14.0),
                FAIL,
            );
        }

        // Wymiary na modelu.
        if self.show_dims {
            let lbl = |p: [f32; 3], t: String, col: Color32| {
                if let Some(pos) = self.camera.project(p, rect)
                    && rect.contains(pos)
                {
                    let galley = painter.layout_no_wrap(t, mono(11.5), col);
                    let r = Align2::CENTER_CENTER.anchor_size(pos, galley.size()).expand2(vec2(5.0, 2.0));
                    painter.rect_filled(r, 1.0, Color32::from_rgba_unmultiplied(10, 10, 10, 215));
                    painter.rect_stroke(r, 1.0, Stroke::new(1.0, col.gamma_multiply(0.6)), egui::StrokeKind::Inside);
                    painter.galley(r.min + vec2(5.0, 2.0), galley, col);
                }
            };
            let (hx, hy) = (s[0] / 2.0, s[1] / 2.0);
            lbl([0.0, -hy - 4.0, 0.0], format!("X {:.1}", s[0]), AMBER);
            lbl([-hx - 4.0, 0.0, 0.0], format!("Y {:.1}", s[1]), AMBER);
            lbl([-hx - 2.0, -hy - 2.0, s[2] * 0.5], format!("Z {:.1}", s[2]), AMBER);
        }

        // HUD.
        corner_brackets(&painter, rect.shrink(10.0), 22.0, AMBER_DIM);
        let shade = Color32::from_rgba_unmultiplied(12, 13, 15, 200);
        painter.rect_filled(
            egui::Rect::from_min_size(rect.left_top() + vec2(16.0, 14.0), vec2(430.0, 42.0)),
            2.0,
            shade,
        );
        painter.rect_filled(
            egui::Rect::from_min_size(rect.left_bottom() + vec2(16.0, -38.0), vec2(470.0, 24.0)),
            2.0,
            shade,
        );
        let mod_name = match self.project.module {
            ModuleKind::Bin => "POJEMNIK",
            ModuleKind::Baseplate => "PŁYTA BAZOWA",
            ModuleKind::Lid => "POKRYWA-SIATKA",
        };
        painter.text(
            rect.left_top() + vec2(22.0, 20.0),
            Align2::LEFT_TOP,
            format!("VIEWPORT 01 // {mod_name}"),
            mono(12.0),
            TEXT,
        );
        painter.text(
            rect.left_top() + vec2(22.0, 38.0),
            Align2::LEFT_TOP,
            format!(
                "STÓŁ {:.0}×{:.0}  │  WARSTWA {:.2} mm  │  {}",
                self.project.printer.bed_x,
                self.project.printer.bed_y,
                self.project.printer.layer_height,
                if self.fits_bed() { "MIEŚCI SIĘ" } else { "POZA STOŁEM" }
            ),
            mono(10.5),
            if self.fits_bed() { TEXT_DIM } else { FAIL },
        );
        painter.text(
            rect.left_bottom() + vec2(22.0, -20.0),
            Align2::LEFT_BOTTOM,
            "LPM: OBRÓT   PPM/ŚPM: PRZESUW   KÓŁKO: ZOOM   2×LPM: RESET",
            mono(10.5),
            TEXT_DIM,
        );

        // Przyciski widoku.
        let mut x = rect.right() - 22.0;
        let y = rect.top() + 18.0;
        let mut put = |ui: &mut egui::Ui, text: &str, on: bool| -> bool {
            let w = 20.0 + ui.painter().layout_no_wrap(text.to_owned(), mono(11.0), TEXT).size().x;
            x -= w;
            let r = egui::Rect::from_min_size(pos2(x, y), vec2(w, 24.0));
            x -= 6.0;
            let b = egui::Button::new(RichText::new(text).font(mono(11.0)).color(if on { Color32::from_rgb(16, 16, 16) } else { TEXT }))
                .fill(if on { AMBER } else { Color32::from_rgba_unmultiplied(30, 33, 37, 230) })
                .stroke(Stroke::new(1.0, if on { AMBER } else { STEEL }));
            ui.put(r, b).clicked()
        };
        if put(ui, "WYMIARY", self.show_dims) {
            self.show_dims = !self.show_dims;
        }
        if put(ui, "WARSTWY", self.show_layers) {
            self.show_layers = !self.show_layers;
        }
        let base = Camera::iso(s);
        if put(ui, "BOK", false) {
            self.camera = Camera { yaw: std::f32::consts::PI, pitch: 0.0, ..base };
        }
        if put(ui, "PRZÓD", false) {
            self.camera = Camera { yaw: -std::f32::consts::FRAC_PI_2, pitch: 0.0, ..base };
        }
        if put(ui, "GÓRA", false) {
            self.camera = Camera { yaw: -std::f32::consts::FRAC_PI_2, pitch: 1.45, ..base };
        }
        if put(ui, "ISO", false) {
            self.camera = base;
        }
    }
}

impl eframe::App for StudioApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.rebuild_if_needed();

        egui::Panel::top("top")
            .exact_size(66.0)
            .frame(egui::Frame::new().fill(BG_DEEP))
            .show(ui, |ui| self.top_bar(ui));

        egui::Panel::bottom("status")
            .exact_size(26.0)
            .frame(
                egui::Frame::new()
                    .fill(BG_DEEP)
                    .stroke(Stroke::new(1.0, Color32::from_rgb(40, 44, 49))),
            )
            .show(ui, |ui| self.status_bar(ui));

        let side = egui::Frame::new().fill(BG_PANEL).inner_margin(Margin::symmetric(10, 0));
        egui::Panel::left("params")
            .default_size(340.0)
            .resizable(true)
            .frame(side)
            .show(ui, |ui| self.params_panel(ui));

        egui::Panel::right("report")
            .default_size(320.0)
            .resizable(true)
            .frame(side)
            .show(ui, |ui| self.report_panel(ui));

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG_DEEP))
            .show(ui, |ui| self.viewport_panel(ui));

        let ctx = ui.ctx().clone();
        self.db_window(&ctx);
        self.save_dialog_ui(&ctx);
    }

    fn on_exit(&mut self, gl: Option<&glow::Context>) {
        if let (Some(gl), Some(v)) = (gl, &self.viewport) {
            v.lock().unwrap().destroy(gl);
        }
    }
}

// ---------------------------------------------------------------------------
// Pomocnicze widżety

fn grid(ui: &mut egui::Ui, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Grid::new(id)
        .num_columns(2)
        .spacing([14.0, 6.0])
        .min_col_width(96.0)
        .show(ui, add);
}

#[allow(clippy::too_many_arguments)]
fn row_f32(
    ui: &mut egui::Ui,
    label: &str,
    hint: &str,
    v: &mut f32,
    range: RangeInclusive<f32>,
    speed: f64,
    suffix: &str,
    decimals: usize,
) {
    let l = ui.label(dim(label));
    if !hint.is_empty() {
        l.on_hover_text(hint);
    }
    ui.add_sized(
        vec2(150.0, 22.0),
        egui::DragValue::new(v)
            .range(range)
            .speed(speed)
            .suffix(suffix)
            .fixed_decimals(decimals),
    );
    ui.end_row();
}

fn row_u32(ui: &mut egui::Ui, label: &str, hint: &str, v: &mut u32, range: RangeInclusive<u32>) {
    ui.label(dim(label)).on_hover_text(hint);
    ui.add(egui::Slider::new(v, range));
    ui.end_row();
}

fn big_stat(ui: &mut egui::Ui, label: &str, v: &str, unit: &str, col: Color32) {
    egui::Frame::new()
        .fill(BG_DEEP)
        .stroke(Stroke::new(1.0, Color32::from_rgb(46, 50, 56)))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_min_width(112.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(dim(label));
                ui.horizontal(|ui| {
                    ui.label(RichText::new(v).font(mono(22.0)).color(col).strong());
                    if !unit.is_empty() {
                        ui.label(RichText::new(unit).font(mono(12.0)).color(TEXT_DIM));
                    }
                });
            });
        });
}

fn fmt_time(s: f64) -> String {
    let m = (s / 60.0).round() as u64;
    format!("{}h{:02}", m / 60, m % 60)
}

fn fmt_int(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(' ');
        }
        out.push(ch);
    }
    out
}
