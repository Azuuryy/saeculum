//! Saeculum client: draws the simulated map, lets you inspect locations and
//! run the clock.
//!
//! ```sh
//! cargo run -p map-builder --release     # once, to create assets/map/europe
//! cargo run -p client --release -- --map assets/map/europe/map.ron
//! ```
//!
//! The client only reads the simulation. It never changes the `World` except
//! by advancing the clock, which is driven by the frame time here, not inside
//! `sim-core`.

mod input;
mod render;
mod ui;
mod view;

use std::path::{Path, PathBuf};

use anyhow::Result;
use bevy::prelude::*;
use bevy::window::{Window, WindowPlugin};
use bevy_egui::{EguiPlugin, EguiPrimaryContextPass};
use clap::Parser;
use sim_core::{LocId, World};
use sim_data::map::MapFile;
use sim_data::{load_map, world_from_map};

use view::IdMap;

#[derive(Parser, Debug)]
#[command(about = "Saeculum client: map view and location inspector")]
struct Args {
    /// Map file written by map-builder.
    #[arg(long, default_value = "assets/map/europe/map.ron")]
    map: PathBuf,
    /// Load the map, build the world and colour table, then exit without a window.
    #[arg(long)]
    check: bool,
}

/// The validated map definition plus the CPU copy of its location-ID texture.
#[derive(Resource)]
pub struct MapData {
    pub file: MapFile,
    pub id_map: IdMap,
}

/// The simulation. Read here, advanced only by `advance_sim`.
#[derive(Resource)]
pub struct Sim(pub World);

/// Game speed (an index into `view::SPEED_DAYS_PER_SECOND`) and the fraction of a day carried over.
#[derive(Resource, Default)]
pub struct SimClock {
    pub speed: usize,
    pub carry: f64,
}

/// Camera state in world units (texels). `scale` is texels per logical pixel.
#[derive(Resource)]
pub struct View {
    pub center: Vec2,
    pub scale: f32,
    pub fitted: bool,
}

impl Default for View {
    fn default() -> Self {
        Self {
            center: Vec2::ZERO,
            scale: 1.0,
            fitted: false,
        }
    }
}

#[derive(Resource, Default)]
pub struct Selection {
    pub hovered: Option<LocId>,
    pub selected: Option<LocId>,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let loaded = anyhow::Context::with_context(load_map(&args.map), || {
        format!("loading {}", args.map.display())
    })?;
    let id_map = load_id_texture(&args.map, &loaded.file)?;
    anyhow::Context::with_context(
        id_map
            .validate(loaded.file.locations.len())
            .map_err(anyhow::Error::msg),
        || format!("checking {}", args.map.display()),
    )?;
    let world = anyhow::Context::context(world_from_map(&loaded), "building the starting world")?;

    if args.check {
        let mut lut = Vec::new();
        view::build_lut(&world, view::MapMode::Owner, &mut lut);
        view::build_lut(&world, view::MapMode::Development, &mut lut);
        println!(
            "ok: {} locations, {} countries, {}x{} location texture, {} lookup entries",
            loaded.file.locations.len(),
            loaded.file.geo_countries.len(),
            id_map.width,
            id_map.height,
            lut.len()
        );
        return Ok(());
    }

    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Saeculum".into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins(EguiPlugin::default())
        .add_plugins(render::MapRenderPlugin)
        .insert_resource(MapData {
            file: loaded.file,
            id_map,
        })
        .insert_resource(Sim(world))
        .init_resource::<SimClock>()
        .init_resource::<View>()
        .init_resource::<Selection>()
        .add_systems(Startup, (render::setup_camera, render::setup_map).chain())
        .add_systems(
            Update,
            (
                advance_sim,
                input::fit_view,
                input::camera_controls,
                input::pick,
                render::update_lut,
                render::sync_material,
                render::apply_view,
            )
                .chain(),
        )
        .add_systems(EguiPrimaryContextPass, ui::draw)
        .run();
    Ok(())
}

/// Advances the simulation by the days the clock owes for this frame.
fn advance_sim(time: Res<Time>, mut clock: ResMut<SimClock>, mut sim: ResMut<Sim>) {
    let (days, carry) = view::days_to_advance(clock.speed, time.delta_secs_f64(), clock.carry);
    clock.carry = carry;
    for _ in 0..days {
        sim.0.advance_day();
    }
}

/// Reads the location-ID texture next to the map file, as named in its metadata.
fn load_id_texture(map_path: &Path, file: &MapFile) -> Result<IdMap> {
    let dir = map_path.parent().unwrap_or(Path::new("."));
    let path = dir.join(&file.meta.id_texture);
    let opened = anyhow::Context::with_context(image::open(&path), || {
        format!("reading location texture {}", path.display())
    })?;
    let img = opened.to_rgba8();
    if img.width() != file.meta.width || img.height() != file.meta.height {
        anyhow::bail!(
            "location texture is {}x{}, the map file says {}x{}",
            img.width(),
            img.height(),
            file.meta.width,
            file.meta.height
        );
    }
    Ok(IdMap {
        width: img.width(),
        height: img.height(),
        rgba: img.into_raw(),
    })
}
