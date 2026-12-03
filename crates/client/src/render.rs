//! Map drawing. One quad textured with the location-ID texture. The shader looks
//! up each location's colour in a lookup table, so changing the map mode or an
//! owner rewrites only the table, never the map.

use bevy::asset::{AssetPath, RenderAssetUsages, embedded_asset, embedded_path};
use bevy::mesh::{Indices, Mesh, Mesh2d, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Extent3d, TextureDimension, TextureFormat};
use bevy::shader::ShaderRef;
use bevy::sprite_render::{AlphaMode2d, Material2d, Material2dPlugin, MeshMaterial2d};

use crate::view::{self, LutEntry, MapMode};
use crate::{MapData, Selection, Sim, View};

/// The lookup table has this many entries per row, so it stays within GPU texture
/// width limits however many locations the map has.
pub const LUT_ROW: u32 = 256;

/// Colours the map: the location-ID texture plus the per-location lookup table.
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct MapMaterial {
    #[texture(0)]
    pub id_map: Handle<Image>,
    #[texture(1)]
    pub lut: Handle<Image>,
    /// x: lookup entries, y: selected id (or -1), z: hovered id (or -1), w: unused.
    #[uniform(2)]
    pub params: Vec4,
}

impl Material2d for MapMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("shaders/map.wesl")).with_source("embedded"),
        )
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        // Water texels are discarded in the shader, so the rest is opaque.
        AlphaMode2d::Opaque
    }
}

pub struct MapRenderPlugin;

impl Plugin for MapRenderPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "shaders/map.wesl");
        app.add_plugins(Material2dPlugin::<MapMaterial>::default())
            .init_resource::<LutState>();
    }
}

/// Which map mode is shown, and whether the lookup table must be rebuilt.
#[derive(Resource)]
pub struct LutState {
    pub mode: MapMode,
    /// Set when the mode or the data behind the colours changes. Cleared after a rebuild.
    pub dirty: bool,
    scratch: Vec<LutEntry>,
}

impl Default for LutState {
    fn default() -> Self {
        Self {
            mode: MapMode::default(),
            dirty: true,
            scratch: Vec::new(),
        }
    }
}

/// Handles of the map's GPU-facing assets, created once at startup.
#[derive(Resource)]
pub struct MapHandles {
    pub lut: Handle<Image>,
    pub material: Handle<MapMaterial>,
    pub n_locations: usize,
}

pub fn setup_camera(mut commands: Commands) {
    commands.spawn((Camera2d, Transform::default()));
}

/// Spawns the map quad. Texel `(x, y)` is world point `(x - w/2, h/2 - y)`, so one
/// world unit is one texel and the view scale is in texels per pixel.
pub fn setup_map(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<MapMaterial>>,
    data: Res<MapData>,
) {
    let n = data.file.locations.len();
    let id = &data.id_map;

    let id_image = images.add(Image::new(
        Extent3d {
            width: id.width,
            height: id.height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        id.rgba.clone(),
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::default(),
    ));

    let rows = (n as u32).div_ceil(LUT_ROW).max(1);
    let lut = images.add(Image::new(
        Extent3d {
            width: LUT_ROW,
            height: rows,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        vec![0; (LUT_ROW * rows * 4) as usize],
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::default(),
    ));

    let (hw, hh) = (id.width as f32 * 0.5, id.height as f32 * 0.5);
    let mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![
            [-hw, hh, 0.0],
            [hw, hh, 0.0],
            [hw, -hh, 0.0],
            [-hw, -hh, 0.0],
        ],
    )
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_UV_0,
        vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
    )
    .with_inserted_indices(Indices::U32(vec![0, 2, 1, 0, 3, 2]));

    let material = materials.add(MapMaterial {
        id_map: id_image,
        lut: lut.clone(),
        params: Vec4::new(n as f32, -1.0, -1.0, 0.0),
    });

    commands.spawn((
        Mesh2d(meshes.add(mesh)),
        MeshMaterial2d(material.clone()),
        Transform::default(),
    ));
    commands.insert_resource(MapHandles {
        lut,
        material,
        n_locations: n,
    });
}

/// Rebuilds the lookup table when the map mode changed. Never runs per frame otherwise.
pub fn update_lut(
    mut state: ResMut<LutState>,
    handles: Option<Res<MapHandles>>,
    sim: Res<Sim>,
    mut images: ResMut<Assets<Image>>,
) {
    let Some(handles) = handles else { return };
    if !state.dirty {
        return;
    }
    let state = &mut *state;
    view::build_lut(&sim.0, state.mode, &mut state.scratch);
    let Some(mut image) = images.get_mut(&handles.lut) else {
        return;
    };
    let Some(data) = image.data.as_mut() else {
        return;
    };
    for (i, entry) in state.scratch.iter().enumerate() {
        data[i * 4..i * 4 + 4].copy_from_slice(entry);
    }
    state.dirty = false;
}

/// Pushes the selection and hover into the material, only when they changed.
pub fn sync_material(
    selection: Res<Selection>,
    handles: Option<Res<MapHandles>>,
    mut materials: ResMut<Assets<MapMaterial>>,
) {
    let Some(handles) = handles else { return };
    let want = Vec4::new(
        handles.n_locations as f32,
        selection.selected.map_or(-1.0, |l| l.0 as f32),
        selection.hovered.map_or(-1.0, |l| l.0 as f32),
        0.0,
    );
    let Some(current) = materials.get(&handles.material) else {
        return;
    };
    if current.params == want {
        return;
    }
    if let Some(mut material) = materials.get_mut(&handles.material) {
        material.params = want;
    }
}

/// Applies the pan and zoom state to the 2D camera.
pub fn apply_view(
    view: Res<View>,
    mut cameras: Query<(&mut Transform, &mut Projection), With<Camera2d>>,
) {
    for (mut transform, mut projection) in &mut cameras {
        transform.translation = view.center.extend(0.0);
        if let Projection::Orthographic(ortho) = &mut *projection {
            ortho.scale = view.scale;
        }
    }
}
