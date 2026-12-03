//! egui panels: the clock and map-mode controls, and the location inspector.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};
use sim_core::PopType;
use sim_core::date::DAYS_PER_YEAR;

use crate::render::LutState;
use crate::view::{self, LocationInfo, MapMode};
use crate::{MapData, Selection, Sim, SimClock};

const SPEED_LABELS: [&str; 5] = ["Pause", "1 day/s", "4 days/s", "16 days/s", "64 days/s"];

pub fn draw(
    mut contexts: EguiContexts,
    mut clock: ResMut<SimClock>,
    mut lut: ResMut<LutState>,
    selection: Res<Selection>,
    data: Res<MapData>,
    sim: Res<Sim>,
) {
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };

    egui::Window::new("Time")
        .title_bar(false)
        .resizable(false)
        .anchor(egui::Align2::LEFT_TOP, [8.0, 8.0])
        .show(ctx, |ui| {
            let date = sim.0.date();
            ui.label(format!(
                "Year {}, day {}",
                date.year(),
                date.day % DAYS_PER_YEAR + 1
            ));
            ui.horizontal(|ui| {
                for (i, label) in SPEED_LABELS.iter().enumerate() {
                    if ui.selectable_label(clock.speed == i, *label).clicked() {
                        clock.speed = i;
                    }
                }
            });
            ui.horizontal(|ui| {
                for mode in MapMode::ALL {
                    if ui
                        .selectable_label(lut.mode == mode, mode.label())
                        .clicked()
                        && lut.mode != mode
                    {
                        lut.mode = mode;
                        lut.dirty = true;
                    }
                }
            });
        });

    egui::Window::new("Location")
        .resizable(false)
        .default_width(280.0)
        .anchor(egui::Align2::RIGHT_TOP, [-8.0, 8.0])
        .show(ctx, |ui| {
            let info = selection
                .selected
                .and_then(|id| view::inspect(&data.file, &sim.0, id));
            match info {
                None => {
                    ui.label("Click a location to inspect it.");
                    ui.weak("Pan: middle or right drag. Zoom: mouse wheel.");
                }
                Some(info) => show_location(ui, &info),
            }
        });
}

fn show_location(ui: &mut egui::Ui, info: &LocationInfo) {
    match &info.name {
        Some(name) => ui.heading(name),
        None => ui.heading(format!("Location {}", info.id.0)),
    };
    egui::Grid::new("location_facts")
        .num_columns(2)
        .striped(true)
        .show(ui, |ui| {
            ui.label("Province");
            ui.label(format!("{}", info.province));
            ui.end_row();

            ui.label("Area");
            ui.label(format!("{:.0} km²", info.area_km2));
            ui.end_row();

            ui.label("Owner");
            ui.label(info.owner.as_deref().unwrap_or("Unowned"));
            ui.end_row();

            ui.label("Development");
            ui.label(format!("{:.2}", info.development));
            ui.end_row();

            ui.label("Tax modifier");
            ui.label(format!("{:+.0}%", (info.tax_multiplier - 1.0) * 100.0));
            ui.end_row();
        });

    ui.separator();
    ui.strong("Population");
    egui::Grid::new("location_pops")
        .num_columns(2)
        .striped(true)
        .show(ui, |ui| {
            for t in PopType::ALL {
                ui.label(pop_label(t));
                ui.label(format!("{:.0}", info.pops[t.index()]));
                ui.end_row();
            }
        });

    ui.separator();
    ui.strong("Income per week");
    egui::Grid::new("location_income")
        .num_columns(2)
        .striped(true)
        .show(ui, |ui| {
            let mut raw_total = 0.0f32;
            for t in PopType::ALL {
                let raw = info.tax_before_modifier[t.index()];
                raw_total += raw;
                ui.label(format!("{} tax", pop_label(t)));
                ui.label(format!("{raw:.3}"));
                ui.end_row();
            }
            ui.label("Before modifier");
            ui.label(format!("{raw_total:.3}"));
            ui.end_row();
            ui.label("Modifier");
            ui.label(format!("× {:.2}", info.tax_multiplier));
            ui.end_row();
            ui.label("Income");
            ui.label(format!("{:.3}", info.income));
            ui.end_row();
        });

    if let Some(treasury) = info.owner_treasury {
        ui.separator();
        ui.label(format!("Owner treasury: {treasury:.1}"));
    }
    ui.weak("Pop types and tax rates are placeholders, not tuned values.");
}

fn pop_label(t: PopType) -> &'static str {
    match t {
        PopType::Peasants => "Peasants",
        PopType::Burghers => "Burghers",
        PopType::Nobles => "Nobles",
        PopType::Clergy => "Clergy",
    }
}
