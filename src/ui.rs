//! Settings window using egui/eframe.
//!
//! Opens from tray → "Settings" menu item.
//! Shows live temperature, throttle state, history chart, and curve editor.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use crate::config::CurvePoint;
use crate::AppState;

const MAX_HISTORY: usize = 600; // 10 minutes at 1/sec

// ── Shared history writer (called from monitor thread) ────

#[derive(Clone)]
pub struct TempRecord {
    pub time_secs: f64,
    pub temp_c: f32,
    pub throttle_pct: u8,
}

pub fn record_reading(
    state: &Arc<Mutex<AppState>>,
    temp_c: f32,
    throttle_pct: u8,
) {
    let mut s = state.lock().unwrap();
    let time = s.start_time.elapsed().as_secs_f64();
    s.temp_history.push_back(TempRecord {
        time_secs: time,
        temp_c,
        throttle_pct: throttle_pct,
    });
    while s.temp_history.len() > MAX_HISTORY {
        s.temp_history.pop_front();
    }
}

// ── Open settings window ──────────────────────────────────

pub fn open_settings(state: Arc<Mutex<AppState>>) {
    let already_open = state
        .lock()
        .unwrap()
        .settings_open
        .load(Ordering::Relaxed);
    if already_open {
        return;
    }
    state
        .lock()
        .unwrap()
        .settings_open
        .store(true, Ordering::Relaxed);

    let state_ptr = state.clone();
    std::thread::spawn(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let options = eframe::NativeOptions {
                viewport: egui::ViewportBuilder::default()
                    .with_inner_size([720.0, 620.0])
                    .with_min_inner_size([500.0, 400.0])
                    .with_title("Ryzen Fan Curve Settings"),
                ..Default::default()
            };

            eframe::run_native(
                "Ryzen Fan Curve Settings",
                options,
                Box::new(|_cc| Ok(Box::new(SettingsWindow::new(state)))),
            )
        }));

        match result {
            Ok(Ok(_)) => log::info!("Settings window closed normally"),
            Ok(Err(e)) => log::error!("Settings window error: {e}"),
            Err(panic_val) => {
                let msg = if let Some(s) = panic_val.downcast_ref::<&str>() {
                    s.to_string()
                } else if let Some(s) = panic_val.downcast_ref::<String>() {
                    s.clone()
                } else {
                    "unknown panic".to_string()
                };
                log::error!("Settings window panicked: {msg}");
            }
        }

        // Always clear the flag so Settings can be reopened
        state_ptr
            .lock()
            .unwrap()
            .settings_open
            .store(false, Ordering::Relaxed);
    });
}

// ── Settings window ───────────────────────────────────────

struct SettingsWindow {
    state: Arc<Mutex<AppState>>,
    /// Local copy of curve being edited (committed on Save)
    edit_curve: Vec<CurvePoint>,
    curve_dirty: bool,
}

impl SettingsWindow {
    fn new(state: Arc<Mutex<AppState>>) -> Self {
        let curve = state.lock().unwrap().config.curve.clone();
        Self {
            state,
            edit_curve: curve,
            curve_dirty: false,
        }
    }

    fn snapshot(&self) -> AppStateSnapshot {
        let s = self.state.lock().unwrap();
        AppStateSnapshot {
            enabled: s.enabled,
            cpu_temp: s.cpu_temp,
            throttle_percent: s.throttle_percent,
            backend_name: s.backend_name.clone(),
            history: s.temp_history.iter().cloned().collect(),
            start_time: s.start_time,
        }
    }
}

struct AppStateSnapshot {
    enabled: bool,
    cpu_temp: f32,
    throttle_percent: u8,
    backend_name: String,
    history: Vec<TempRecord>,
    start_time: std::time::Instant,
}

impl eframe::App for SettingsWindow {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Request repaint every 500ms for live updates
        ctx.request_repaint_after(std::time::Duration::from_millis(500));

        let snap = self.snapshot();

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new("🌡️ Ryzen Fan Curve")
                        .size(20.0)
                        .strong(),
                );
                ui.add_space(8.0);
            });

            // ── Status panel ──────────────────────────────
            ui.group(|ui| {
                ui.label(
                    egui::RichText::new("Status").size(14.0).strong(),
                );
                ui.add_space(4.0);

                egui::Grid::new("status_grid")
                    .num_columns(4)
                    .spacing([12.0, 4.0])
                    .show(ui, |ui| {
                        ui.label("Temperature:");
                        let temp_color = if snap.cpu_temp < 60.0 {
                            egui::Color32::from_rgb(80, 200, 120) // green
                        } else if snap.cpu_temp < 75.0 {
                            egui::Color32::from_rgb(230, 200, 50) // yellow
                        } else if snap.cpu_temp < 85.0 {
                            egui::Color32::from_rgb(240, 140, 40) // orange
                        } else {
                            egui::Color32::from_rgb(230, 60, 60) // red
                        };
                        ui.label(
                            egui::RichText::new(format!(
                                "{:.1}°C",
                                snap.cpu_temp
                            ))
                            .size(16.0)
                            .color(temp_color)
                            .strong(),
                        );

                        ui.label("Throttle:");
                        ui.label(
                            egui::RichText::new(format!(
                                "{}%",
                                snap.throttle_percent
                            ))
                            .size(16.0)
                            .strong(),
                        );
                        ui.end_row();

                        ui.label("Backend:");
                        ui.label(&snap.backend_name);
                        ui.label("Status:");
                        if snap.enabled {
                            ui.colored_label(
                                egui::Color32::from_rgb(80, 200, 120),
                                "✅ Active",
                            );
                        } else {
                            ui.colored_label(
                                egui::Color32::from_rgb(200, 80, 80),
                                "⛔ Disabled",
                            );
                        }
                        ui.end_row();
                    });
            });

            ui.add_space(8.0);

            // ── Temperature history chart ─────────────────
            ui.group(|ui| {
                ui.label(
                    egui::RichText::new("Temperature History")
                        .size(14.0)
                        .strong(),
                );
                ui.add_space(4.0);

                let available = ui.available_size();
                let chart_height = 120.0;
                let (rect, response) = ui.allocate_exact_size(
                    egui::vec2(available.x, chart_height),
                    egui::Sense::hover(),
                );

                if ui.is_rect_visible(rect) {
                    draw_temp_chart(ui, rect, &snap);
                }
            });

            ui.add_space(8.0);

            // ── Curve editor ──────────────────────────────
            ui.group(|ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Fan Curve")
                            .size(14.0)
                            .strong(),
                    );
                    if self.curve_dirty {
                        ui.colored_label(
                            egui::Color32::YELLOW,
                            "(unsaved changes)",
                        );
                    }
                });
                ui.add_space(4.0);

                // Curve point table
                let mut to_remove: Option<usize> = None;
                let mut to_add = false;

                egui::Grid::new("curve_grid")
                    .num_columns(4)
                    .spacing([8.0, 4.0])
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new("Temp °C")
                                .strong()
                                .small(),
                        );
                        ui.label(
                            egui::RichText::new("Max CPU %")
                                .strong()
                                .small(),
                        );
                        ui.label("");
                        ui.end_row();

                        let curve_len = self.edit_curve.len();
                        for (i, point) in self.edit_curve.iter_mut().enumerate()
                        {
                            // Temperature
                            let temp_resp = ui.add(
                                egui::DragValue::new(&mut point.temp_c)
                                    .range(30..=110)
                                    .speed(0.5)
                                    .suffix("°C"),
                            );
                            if temp_resp.changed() {
                                self.curve_dirty = true;
                            }

                            // Throttle
                            let thr_resp = ui.add(
                                egui::DragValue::new(&mut point.throttle_pct)
                                    .range(5..=100)
                                    .speed(1.0)
                                    .suffix("%"),
                            );
                            if thr_resp.changed() {
                                self.curve_dirty = true;
                            }

                            // Color indicator
                            let color = temp_to_color(point.temp_c as f32);
                            let pt = ui.cursor().min + egui::vec2(6.0, 8.0);
                            ui.painter().circle_filled(
                                pt,
                                5.0,
                                color,
                            );
                            ui.add_space(12.0);

                            // Delete button (min 2 points)
                            if curve_len > 2 {
                                if ui.small_button("✕").clicked() {
                                    to_remove = Some(i);
                                    self.curve_dirty = true;
                                }
                            } else {
                                ui.add_space(30.0);
                            }

                            ui.end_row();
                        }
                    });

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.button("+ Add Point").clicked() {
                        to_add = true;
                        self.curve_dirty = true;
                    }
                });

                // Apply additions/removals
                if let Some(idx) = to_remove {
                    self.edit_curve.remove(idx);
                }
                if to_add {
                    // Add midpoint between last two points
                    let last = self.edit_curve.last().cloned().unwrap_or(
                        CurvePoint { temp_c: 95, throttle_pct: 30 },
                    );
                    let new_temp = (last.temp_c as i16 + 5).clamp(30, 110) as u8;
                    self.edit_curve.push(CurvePoint {
                        temp_c: new_temp,
                        throttle_pct: last.throttle_pct.saturating_sub(10),
                    });
                    self.edit_curve
                        .sort_by_key(|p| p.temp_c);
                }

                ui.add_space(4.0);

                // Curve preview chart
                let available = ui.available_size();
                let chart_height = 130.0;
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(available.x, chart_height),
                    egui::Sense::hover(),
                );
                if ui.is_rect_visible(rect) {
                    draw_curve_preview(
                        ui,
                        rect,
                        &self.edit_curve,
                        snap.cpu_temp,
                    );
                }
            });

            ui.add_space(8.0);

            // ── Action buttons ────────────────────────────
            ui.horizontal(|ui| {
                if ui.button("Reset Defaults").clicked() {
                    let defaults = crate::config::Config::default();
                    self.edit_curve = defaults.curve;
                    self.curve_dirty = true;
                }

                if ui
                    .add_enabled(
                        self.curve_dirty,
                        egui::Button::new("💾 Save Curve"),
                    )
                    .clicked()
                {
                    self.edit_curve
                        .sort_by_key(|p| p.temp_c);
                    let mut s = self.state.lock().unwrap();
                    s.config.curve = self.edit_curve.clone();
                    if !s.config.config_path.is_empty() {
                        let path =
                            std::path::Path::new(&s.config.config_path);
                        if let Err(e) = crate::config::Config::save_curve(
                            path,
                            &s.config,
                        ) {
                            log::error!("Failed to save config: {e}");
                        } else {
                            log::info!("Config saved to {}", s.config.config_path);
                            self.curve_dirty = false;
                        }
                    }
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = if snap.enabled { "Disable" } else { "Enable" };
                    if ui.button(label).clicked() {
                        let mut s = self.state.lock().unwrap();
                        s.enabled = !s.enabled;
                    }
                });
            });
        });
    }
}

// ── Chart drawing helpers ─────────────────────────────────

fn temp_to_color(temp: f32) -> egui::Color32 {
    if temp < 60.0 {
        egui::Color32::from_rgb(80, 200, 120)
    } else if temp < 75.0 {
        egui::Color32::from_rgb(230, 200, 50)
    } else if temp < 85.0 {
        egui::Color32::from_rgb(240, 140, 40)
    } else {
        egui::Color32::from_rgb(230, 60, 60)
    }
}

fn draw_temp_chart(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    snap: &AppStateSnapshot,
) {
    let painter = ui.painter_at(rect);
    let pad = 40.0;
    let plot_rect = egui::Rect::from_min_max(
        rect.min + egui::vec2(pad, 10.0),
        rect.max - egui::vec2(10.0, 20.0),
    );

    // Background
    painter.rect_filled(rect, 2.0, egui::Color32::from_rgb(30, 30, 35));

    // Y axis: 40–100°C
    let y_min = 40.0f32;
    let y_max = 100.0f32;
    let y_range = y_max - y_min;

    // Grid lines
    for temp in [50.0f32, 60.0, 70.0, 80.0, 90.0] {
        let y = plot_rect.bottom()
            - ((temp - y_min) / y_range) * plot_rect.height();
        painter.line_segment(
            [
                egui::pos2(plot_rect.left(), y),
                egui::pos2(plot_rect.right(), y),
            ],
            egui::Stroke::new(0.5, egui::Color32::from_gray(60)),
        );
        painter.text(
            egui::pos2(plot_rect.left() - 4.0, y),
            egui::Align2::RIGHT_CENTER,
            format!("{temp:.0}°"),
            egui::FontId::proportional(10.0),
            egui::Color32::GRAY,
        );
    }

    // Temperature line
    if snap.history.len() >= 2 {
        let time_max = snap.history.last().map(|r| r.time_secs).unwrap_or(1.0);
        let time_window = 300.0; // last 5 minutes
        let time_min = (time_max - time_window).max(0.0);
        let time_range = (time_max - time_min).max(1.0);

        let points: Vec<egui::Pos2> = snap
            .history
            .iter()
            .filter(|r| r.time_secs >= time_min)
            .map(|r| {
                let t = r.time_secs as f32;
                let x = plot_rect.left()
                    + ((t - time_min as f32) / time_range as f32)
                        * plot_rect.width();
                let y = plot_rect.bottom()
                    - ((r.temp_c - y_min) / y_range) * plot_rect.height();
                egui::pos2(x, y)
            })
            .collect();

        if points.len() >= 2 {
            // Fill area under curve
            let mut fill_points = points.clone();
            fill_points.push(egui::pos2(
                points.last().unwrap().x,
                plot_rect.bottom(),
            ));
            fill_points.push(egui::pos2(points[0].x, plot_rect.bottom()));

            let fill_color =
                egui::Color32::from_rgba_unmultiplied(80, 200, 120, 30);
            painter.add(egui::Shape::convex_polygon(
                fill_points,
                fill_color,
                egui::Stroke::NONE,
            ));

            // Line
            painter.add(egui::Shape::line(
                points,
                egui::Stroke::new(2.0, egui::Color32::from_rgb(80, 200, 120)),
            ));
        }
    }

    // Current temp indicator
    if snap.cpu_temp > 0.0 {
        let y = plot_rect.bottom()
            - ((snap.cpu_temp - y_min) / y_range) * plot_rect.height();
        let x = plot_rect.right();
        painter.circle_filled(
            egui::pos2(x, y),
            4.0,
            temp_to_color(snap.cpu_temp),
        );
    }
}

fn draw_curve_preview(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    curve: &[CurvePoint],
    current_temp: f32,
) {
    let painter = ui.painter_at(rect);
    let pad_l = 40.0;
    let pad_b = 25.0;
    let plot_rect = egui::Rect::from_min_max(
        rect.min + egui::vec2(pad_l, 10.0),
        rect.max - egui::vec2(10.0, pad_b),
    );

    // Background
    painter.rect_filled(rect, 2.0, egui::Color32::from_rgb(30, 30, 35));

    // Axes: X = 30–110°C, Y = 0–100%
    let x_min = 30.0f32;
    let x_max = 110.0f32;
    let y_min = 0.0f32;
    let y_max = 100.0f32;
    let x_range = x_max - x_min;
    let y_range = y_max - y_min;

    // Grid
    for temp in [40.0f32, 60.0, 70.0, 80.0, 90.0, 100.0] {
        let x = plot_rect.left()
            + ((temp - x_min) / x_range) * plot_rect.width();
        painter.line_segment(
            [
                egui::pos2(x, plot_rect.top()),
                egui::pos2(x, plot_rect.bottom()),
            ],
            egui::Stroke::new(0.5, egui::Color32::from_gray(60)),
        );
        painter.text(
            egui::pos2(x, plot_rect.bottom() + 4.0),
            egui::Align2::CENTER_TOP,
            format!("{temp:.0}°"),
            egui::FontId::proportional(10.0),
            egui::Color32::GRAY,
        );
    }
    for pct in [25.0f32, 50.0, 75.0, 100.0] {
        let y = plot_rect.bottom()
            - ((pct - y_min) / y_range) * plot_rect.height();
        painter.line_segment(
            [
                egui::pos2(plot_rect.left(), y),
                egui::pos2(plot_rect.right(), y),
            ],
            egui::Stroke::new(0.5, egui::Color32::from_gray(60)),
        );
        painter.text(
            egui::pos2(plot_rect.left() - 4.0, y),
            egui::Align2::RIGHT_CENTER,
            format!("{pct:.0}%"),
            egui::FontId::proportional(10.0),
            egui::Color32::GRAY,
        );
    }

    // Curve line
    if curve.len() >= 2 {
        let points: Vec<egui::Pos2> = curve
            .iter()
            .map(|p| {
                let x = plot_rect.left()
                    + ((p.temp_c as f32 - x_min) / x_range)
                        * plot_rect.width();
                let y = plot_rect.bottom()
                    - ((p.throttle_pct as f32 - y_min) / y_range)
                        * plot_rect.height();
                egui::pos2(x, y)
            })
            .collect();

        // Extend line to edges
        let mut all_points = Vec::new();
        all_points.push(egui::pos2(
            plot_rect.left(),
            points[0].y,
        ));
        all_points.extend_from_slice(&points);
        all_points.push(egui::pos2(
            plot_rect.right(),
            points.last().unwrap().y,
        ));

        painter.add(egui::Shape::line(
            all_points.clone(),
            egui::Stroke::new(2.5, egui::Color32::from_rgb(100, 180, 255)),
        ));

        // Point dots
        for (i, pt) in points.iter().enumerate() {
            let color = if i == 0 || i == points.len() - 1 {
                egui::Color32::WHITE
            } else {
                egui::Color32::from_rgb(100, 180, 255)
            };
            painter.circle_filled(*pt, 4.0, color);
            painter.circle_stroke(*pt, 4.0, egui::Stroke::new(1.0, egui::Color32::BLACK));
        }
    }

    // Current temp vertical line
    if current_temp > 0.0 {
        let x = plot_rect.left()
            + ((current_temp - x_min) / x_range) * plot_rect.width();
        painter.line_segment(
            [
                egui::pos2(x, plot_rect.top()),
                egui::pos2(x, plot_rect.bottom()),
            ],
            egui::Stroke::new(
                1.5,
                egui::Color32::from_rgba_unmultiplied(255, 100, 100, 160),
            ),
        );
        painter.text(
            egui::pos2(x, plot_rect.top() - 2.0),
            egui::Align2::CENTER_BOTTOM,
            format!("{current_temp:.0}°C"),
            egui::FontId::proportional(10.0),
            egui::Color32::from_rgb(255, 100, 100),
        );
    }
}
