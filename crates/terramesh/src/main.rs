//! Terramesh command line.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use tm_cache::Cache;
use tm_core::settings::{Profile, Quality};
use tm_core::{Bbox, Credits, DataSource, Projection, Settings};
use tm_mapdata::{MapData, Style};
use tm_osm::OsmData;
use tm_pipeline::{Stage, Timings};

#[derive(Parser)]
#[command(
    name = "terramesh",
    version,
    about = "Turn any real place into a game-ready 3D level"
)]
struct Cli {
    /// Cache directory (default: TERRAMESH_CACHE_DIR or the OS cache dir).
    #[arg(long, global = true)]
    cache_dir: Option<PathBuf>,
    /// More log output (-v info, -vv debug).
    #[arg(short, long, global = true, action = clap::ArgAction::Count)]
    verbose: u8,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Generate a level for an area.
    Generate(GenerateArgs),
    /// Read an area and write its map model as GeoJSON (for checking data).
    Inspect(InspectArgs),
    /// Inspect or clear the cache.
    Cache {
        #[command(subcommand)]
        action: CacheAction,
    },
}

/// Where the OpenStreetMap data comes from.
#[derive(clap::Args)]
struct InputArgs {
    /// Area as min_lon,min_lat,max_lon,max_lat (WGS84 degrees).
    #[arg(long, allow_hyphen_values = true)]
    bbox: Bbox,
    /// Local .osm.pbf file. Without it the smallest Geofabrik extract is downloaded.
    #[arg(long)]
    osm: Option<PathBuf>,
    /// Overpass API URL to use instead of a .osm.pbf file (your own server).
    #[arg(long, conflicts_with = "osm")]
    overpass: Option<String>,
    /// Style file overriding the default heights and widths.
    #[arg(long)]
    style: Option<PathBuf>,
    /// Extra data read around the area so edge features stay whole, metres.
    #[arg(long, default_value_t = 200.0)]
    buffer: f64,
}

#[derive(clap::Args)]
struct InspectArgs {
    #[command(flatten)]
    input: InputArgs,
    /// Output GeoJSON file.
    #[arg(short, long)]
    out: PathBuf,
}

#[derive(clap::Args)]
struct GenerateArgs {
    #[command(flatten)]
    input: InputArgs,
    /// Output directory.
    #[arg(short, long)]
    out: PathBuf,
    /// Target engine: godot, unity, unreal, blender.
    #[arg(long, default_value = "godot")]
    profile: Profile,
    /// Chunk size in metres (chunk size / terrain spacing must be a power of two).
    #[arg(long, default_value_t = 256.0)]
    chunk_size: f64,
    /// Terrain grid spacing in metres.
    #[arg(long, default_value_t = 2.0)]
    terrain_spacing: f64,
    /// Mesh quality: fast, normal, high.
    #[arg(long, default_value = "normal")]
    quality: Quality,
    /// Local elevation GeoTIFF(s) in lon/lat. Without it Copernicus GLO-30 is downloaded.
    #[arg(long)]
    dem: Vec<PathBuf>,
    /// Seed for random choices.
    #[arg(long, default_value_t = 0)]
    seed: u64,
    /// Print per-stage timings and peak memory.
    #[arg(long)]
    benchmark: bool,
    /// Also write debug data (junction positions) into <out>/debug/.
    #[arg(long)]
    debug: bool,
    /// Write timings as JSON to this file (for CI comparison).
    #[arg(long)]
    benchmark_json: Option<PathBuf>,
}

#[derive(Subcommand)]
enum CacheAction {
    /// Show cache location and size.
    Info,
    /// Delete all cached data.
    Clear,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let level = match cli.verbose {
        0 => "warn",
        1 => "info",
        _ => "debug",
    };
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("TERRAMESH_LOG")
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(level)),
        )
        .with_writer(std::io::stderr)
        .init();

    let cache = Cache::locate(cli.cache_dir.as_deref())?;
    match cli.command {
        Command::Generate(args) => generate(args, &cache),
        Command::Inspect(args) => inspect(args, &cache),
        Command::Cache { action } => match action {
            CacheAction::Info => {
                let u = cache.usage()?;
                println!("cache: {}", cache.root().display());
                println!("files: {}", u.files);
                println!("size:  {:.1} MB", u.bytes as f64 / 1_048_576.0);
                Ok(())
            }
            CacheAction::Clear => {
                cache.clear()?;
                println!("cache cleared: {}", cache.root().display());
                Ok(())
            }
        },
    }
}

fn load_style(path: Option<&Path>) -> Result<Style> {
    match path {
        Some(p) => {
            let text = std::fs::read_to_string(p).with_context(|| format!("reading {}", p.display()))?;
            Ok(Style::parse(&text)?)
        }
        None => Ok(Style::default()),
    }
}

/// Acquire stage: find or download the OSM input. Returns a pbf path, or data
/// already fetched from Overpass.
enum Source {
    Pbf(PathBuf),
    Data(Box<OsmData>),
}

fn acquire(input: &InputArgs, cache: &Cache, read_box: Bbox) -> Result<Source> {
    if let Some(p) = &input.osm {
        anyhow::ensure!(p.is_file(), "OSM file not found: {}", p.display());
        return Ok(Source::Pbf(p.clone()));
    }
    if let Some(url) = &input.overpass {
        return Ok(Source::Data(Box::new(tm_osm::overpass::fetch(url, &read_box)?)));
    }
    let (extract, path) = tm_osm::geofabrik::ensure_extract(cache, &read_box)?;
    tracing::info!(extract = %extract.name, "OSM source");
    Ok(Source::Pbf(path))
}

fn parse(src: Source, read_box: Bbox) -> Result<OsmData> {
    Ok(match src {
        Source::Pbf(p) => tm_osm::read::extract_bbox(&p, read_box)?,
        Source::Data(d) => *d,
    })
}

fn inspect(args: InspectArgs, cache: &Cache) -> Result<()> {
    let style = load_style(args.input.style.as_deref())?;
    let read_box = args.input.bbox.buffered(args.input.buffer);
    let osm = parse(acquire(&args.input, cache, read_box)?, read_box)?;
    let map = tm_mapdata::build(&osm, args.input.bbox, args.input.buffer, &style);
    let gj = tm_mapdata::geojson::to_geojson(&map);
    std::fs::write(&args.out, serde_json::to_vec(&gj)?)
        .with_context(|| format!("writing {}", args.out.display()))?;
    println!("{}", map.summary());
    for (k, v) in &map.stats {
        println!("  {k}: {v}");
    }
    println!("wrote {}", args.out.display());
    Ok(())
}

/// Building materials created on first use, sharing the procedural textures.
#[derive(Default)]
struct Materials {
    textures: std::collections::BTreeMap<u8, usize>,
    materials: std::collections::BTreeMap<tm_geom::building::MatKey, usize>,
    roads: std::collections::BTreeMap<tm_geom::road::RoadMat, usize>,
    water: Option<usize>,
    vegetation: Option<usize>,
    collision: Option<usize>,
}

impl Materials {
    fn get(&mut self, glb: &mut tm_export::GlbBuilder, key: tm_geom::building::MatKey) -> usize {
        use tm_export::textures as tx;
        use tm_geom::building::{FacadeStyle, MatKey, RoofStyle};
        if let Some(m) = self.materials.get(&key) {
            return *m;
        }
        type Make = fn() -> Vec<u8>;
        let (slot, name, colour, make): (u8, &str, [u8; 3], Make) = match key {
            MatKey::Facade(FacadeStyle::Residential, c) => {
                (0, "facade_residential", c, tx::facade_residential)
            }
            MatKey::Facade(FacadeStyle::Commercial, c) => (1, "facade_commercial", c, tx::facade_commercial),
            MatKey::Facade(FacadeStyle::Industrial, c) => (2, "facade_industrial", c, tx::facade_industrial),
            MatKey::Facade(FacadeStyle::Stone, c) => (3, "facade_stone", c, tx::facade_stone),
            MatKey::Roof(RoofStyle::Tiles, c) => (4, "roof_tiles", c, tx::roof_tiles),
            MatKey::Roof(RoofStyle::Flat, c) => (5, "roof_flat", c, tx::roof_flat),
        };
        let tex = *self
            .textures
            .entry(slot)
            .or_insert_with(|| glb.add_texture_rgb_repeat(name, &make(), tx::SIZE as u32, tx::SIZE as u32));
        let lin = colour.map(|v| {
            let c = v as f32 / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        });
        let mut desc = tm_export::MaterialDesc::matte(
            &format!("{name}_{:02x}{:02x}{:02x}", colour[0], colour[1], colour[2]),
            [lin[0], lin[1], lin[2], 1.0],
        );
        desc.roughness = 0.9;
        desc.texture = Some(tex);
        let id = glb.add_material(&desc);
        self.materials.insert(key, id);
        id
    }
}

impl Materials {
    fn road(&mut self, glb: &mut tm_export::GlbBuilder, key: tm_geom::road::RoadMat) -> usize {
        use tm_export::textures as tx;
        use tm_geom::road::RoadMat;
        if let Some(m) = self.roads.get(&key) {
            return *m;
        }
        type Make = fn() -> Vec<u8>;
        let (slot, name, colour, make): (u8, &str, [f32; 3], Make) = match key {
            RoadMat::Lanes => (10, "road_lanes", [1.0; 3], tx::lanes),
            RoadMat::Asphalt => (11, "road_asphalt", [1.0; 3], tx::asphalt),
            RoadMat::Paving => (12, "road_paving", [0.95, 0.9, 0.85], tx::paving),
            RoadMat::Gravel => (13, "road_gravel", [1.0; 3], tx::gravel),
            RoadMat::Sidewalk => (14, "sidewalk", [1.0; 3], tx::sidewalk),
            RoadMat::Concrete => (15, "concrete", [1.0; 3], tx::concrete),
            RoadMat::Rail => (16, "rail", [1.0; 3], tx::rail),
        };
        let tex = *self
            .textures
            .entry(slot)
            .or_insert_with(|| glb.add_texture_rgb_repeat(name, &make(), tx::SIZE as u32, tx::SIZE as u32));
        let mut desc = tm_export::MaterialDesc::matte(name, [colour[0], colour[1], colour[2], 1.0]);
        desc.texture = Some(tex);
        let id = glb.add_material(&desc);
        self.roads.insert(key, id);
        id
    }
}

impl Materials {
    fn water(&mut self, glb: &mut tm_export::GlbBuilder) -> usize {
        *self.water.get_or_insert_with(|| {
            let mut d = tm_export::MaterialDesc::matte("water", [0.16, 0.32, 0.42, 1.0]);
            d.roughness = 0.08;
            glb.add_material(&d)
        })
    }

    fn vegetation(&mut self, glb: &mut tm_export::GlbBuilder) -> usize {
        *self.vegetation.get_or_insert_with(|| {
            use tm_geom::vegetation::{PALETTE_SIZE, palette_rgb};
            let s = PALETTE_SIZE as u32;
            let tex = glb.add_texture_rgb("vegetation_palette", &palette_rgb(), s, s);
            let mut d = tm_export::MaterialDesc::matte("vegetation", [1.0; 4]);
            d.texture = Some(tex);
            glb.add_material(&d)
        })
    }
}

impl Materials {
    fn collision(&mut self, glb: &mut tm_export::GlbBuilder) -> usize {
        *self.collision.get_or_insert_with(|| {
            glb.add_material(&tm_export::MaterialDesc::matte("collision", [1.0, 0.0, 1.0, 1.0]))
        })
    }
}

/// Heightmaps and splatmaps for the profile, in `<out>/terrain/`. Returns their metadata.
fn terrain_extras(
    out: &std::path::Path,
    profile: Profile,
    hf: &tm_core::Heightfield,
    g: &tm_geom::ground::GroundGrid,
    width_m: f64,
    height_m: f64,
) -> Result<Vec<tm_export::heightmap::Meta>> {
    use tm_export::heightmap as hm;
    let dir = out.join("terrain");
    std::fs::create_dir_all(&dir)?;
    // A square covering the whole level from its south-west corner.
    let extent = width_m.max(height_m);
    let want = (extent / hf.spacing).round() as usize + 1;
    let mut metas = Vec::new();
    let write_splat = |size: usize| -> Result<()> {
        let [a, b] = tm_geom::ground::splatmaps(g, size, extent);
        for (i, img) in [a, b].iter().enumerate() {
            let f = std::fs::File::create(dir.join(format!("splat_{i}.png")))?;
            hm::write_png_rgba(img, size, std::io::BufWriter::new(f))?;
        }
        Ok(())
    };
    match profile {
        Profile::Godot | Profile::Unity => {
            let size = hm::engine_size(want, false);
            let sq = hm::resample(hf, size, extent);
            let mut f = std::io::BufWriter::new(std::fs::File::create(dir.join("height.r16"))?);
            let (lo, hi) = hm::write_r16(&sq, &mut f)?;
            metas.push(hm::meta(&sq, "terrain/height.r16", "r16le", lo, hi));
            if profile == Profile::Godot {
                let mut f = std::io::BufWriter::new(std::fs::File::create(dir.join("height.exr"))?);
                hm::write_exr(&sq, &mut f)?;
                metas.push(hm::meta(&sq, "terrain/height.exr", "exr_float_metres", lo, hi));
            }
            write_splat(size)?;
        }
        Profile::Unreal => {
            let size = hm::engine_size(want, true);
            let sq = hm::resample(hf, size, extent);
            let f = std::fs::File::create(dir.join("height.png"))?;
            let (lo, hi) = hm::write_png16(&sq, std::io::BufWriter::new(f))?;
            metas.push(hm::meta(&sq, "terrain/height.png", "png16", lo, hi));
            write_splat(size)?;
        }
        Profile::Blender => {
            let size = want.min(8193);
            let sq = hm::resample(hf, size, extent);
            let mut f = std::io::BufWriter::new(std::fs::File::create(dir.join("height.exr"))?);
            hm::write_exr(&sq, &mut f)?;
            let (lo, hi) = sq
                .data
                .iter()
                .fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v)));
            metas.push(hm::meta(&sq, "terrain/height.exr", "exr_float_metres", lo, hi));
        }
    }
    let legend = serde_json::json!({
        "heightmaps": metas,
        "splatmaps": {
            "files": ["terrain/splat_0.png", "terrain/splat_1.png"],
            "channels": {
                "splat_0": ["grass_meadow", "forest_floor", "rock", "paved"],
                "splat_1": ["farmland", "sand", "water", "scrub_wetland"]
            },
            "row_order": "row 0 is north"
        }
    });
    std::fs::write(dir.join("terrain.json"), serde_json::to_vec_pretty(&legend)?)?;
    Ok(metas)
}

/// Import instructions for the profile, written to IMPORT.txt.
fn import_text(profile: Profile, metas: &[tm_export::heightmap::Meta]) -> String {
    let mut s = String::from("Terramesh export - import notes\n\n");
    s += "level.glb: chunks as child nodes of `terramesh_level`, glTF axes (+y up, -z north), metres.\n";
    s += "instances.json: trees and props by kind, [x, y, z, yaw, scale] in the same axes.\n";
    s += "terrain/: heightmaps and splatmaps, described in terrain/terrain.json.\n\n";
    s += match profile {
        Profile::Godot => {
            "Godot 4: drop level.glb into the project. Nodes named `terrain-col` get a static trimesh body, `buildings-colonly` become collision boxes only. For Terrain3D import terrain/height.exr (heights in metres) or height.r16 with the range below.\n"
        }
        Profile::Unity => {
            "Unity: import level.glb with glTFast. `<chunk>_collision` nodes hold building collision boxes: add a MeshCollider to them and disable their renderer. For Unity Terrain import terrain/height.r16 (Byte order: Windows, depth 16 bit) with the size and height below; splat_0/1.png are alphamaps.\n"
        }
        Profile::Unreal => {
            "Unreal 5: import level.glb (Interchange). `UCX_<mesh>_NN` nodes are convex collision boxes for the building mesh of the same chunk (verify they attach; see docs/engines.md). For Landscape import terrain/height.png with the scale below.\n"
        }
        Profile::Blender => {
            "Blender: File > Import > glTF 2.0. terrain/height.exr holds heights in metres for displacement.\n"
        }
    };
    for m in metas {
        s += &format!(
            "\n{}: {} x {} px, {:.2} m per pixel, heights {:.2} to {:.2} m",
            m.file, m.width, m.height, m.metres_per_pixel, m.min_height_m, m.max_height_m
        );
        if profile == Profile::Unreal {
            s += &format!(
                ", Unreal scale X {:.2} Y {:.2} Z {:.2}",
                m.unreal_scale_cm[0], m.unreal_scale_cm[1], m.unreal_scale_cm[2]
            );
        }
        s += "\n";
    }
    s
}

/// Ground texture resolution in metres per pixel.
const GROUND_TEXEL_M: f64 = 1.0;

fn generate(args: GenerateArgs, cache: &Cache) -> Result<()> {
    use rayon::prelude::*;
    use tm_core::{ChunkGrid, Heightfield, Local};
    use tm_export::{GlbBuilder, MaterialDesc};
    use tm_geom::{Mesh, ground, rtin::Rtin, terrain};

    let settings = Settings {
        profile: args.profile,
        quality: args.quality,
        chunk_size: args.chunk_size,
        terrain_spacing_m: args.terrain_spacing,
        seed: args.seed,
        buffer_m: args.input.buffer,
        ..Settings::default()
    };
    settings.validate()?;
    let grid = ChunkGrid::new(settings.chunk_size);
    let cells = terrain::cells_per_chunk(&grid, settings.terrain_spacing_m).with_context(|| {
        format!(
            "chunk size {} / terrain spacing {} must be a power of two",
            settings.chunk_size, settings.terrain_spacing_m
        )
    })?;
    let max_error = match settings.quality {
        Quality::Fast => 1.0,
        Quality::Normal => 0.3,
        Quality::High => 0.1,
    };
    let style = load_style(args.input.style.as_deref())?;
    std::fs::create_dir_all(&args.out).with_context(|| format!("creating {}", args.out.display()))?;

    let bbox = args.input.bbox;
    let read_box = bbox.buffered(settings.buffer_m);
    let projection = Projection::centered(bbox.center());
    let mut credits = Credits::default();
    let mut timings = Timings::default();
    let mut source = None;
    let mut osm = None;
    let mut map: Option<MapData> = None;
    let mut hf: Option<Heightfield> = None;
    let mut ground_grid: Option<ground::GroundGrid> = None;
    let mut chunk_ids = Vec::new();
    let mut meshes: Vec<Mesh> = Vec::new();
    let mut textures: Vec<Vec<u8>> = Vec::new();
    let mut tex_px = 0u32;
    type RoadData = (
        Vec<f64>,
        Vec<tm_geom::road::Profile>,
        Vec<(usize, tm_geom::road::Profile)>,
    );
    let mut road_data: Option<RoadData> = None;
    let mut road_parts: std::collections::BTreeMap<tm_core::ChunkId, Vec<(tm_geom::road::RoadMat, Mesh)>> =
        Default::default();
    type WaterData = (
        Vec<(usize, tm_geom::road::Profile)>,
        Vec<tm_geom::water::WaterArea>,
        tm_geom::water::SurfaceIndex,
    );
    let mut water_data: Option<WaterData> = None;
    let mut water_parts: std::collections::BTreeMap<tm_core::ChunkId, Mesh> = Default::default();
    let mut instances: Vec<tm_geom::vegetation::Instance> = Vec::new();
    let mut vegetation_parts: std::collections::BTreeMap<tm_core::ChunkId, Mesh> = Default::default();
    let mut collision_parts: std::collections::BTreeMap<tm_core::ChunkId, Vec<Mesh>> = Default::default();
    let mut building_parts: std::collections::BTreeMap<
        tm_core::ChunkId,
        Vec<(tm_geom::building::MatKey, Mesh)>,
    > = Default::default();
    let elevation = if args.dem.is_empty() {
        tm_elevation::Source::Copernicus
    } else {
        tm_elevation::Source::Local(args.dem.clone())
    };

    for stage in Stage::ALL {
        timings.measure(stage, || -> Result<()> {
            match stage {
                Stage::Acquire => {
                    source = Some(acquire(&args.input, cache, read_box)?);
                    credits.add(DataSource::OpenStreetMap);
                }
                Stage::Parse => {
                    osm = Some(parse(source.take().expect("acquired"), read_box)?);
                }
                Stage::MapData => {
                    let m = tm_mapdata::build(osm.as_ref().expect("parsed"), bbox, settings.buffer_m, &style);
                    osm = None;
                    map = Some(m);
                }
                Stage::Ground => {
                    let m = map.as_ref().expect("map built");
                    let (lo, hi) = m.local_extent();
                    chunk_ids = grid.covering(lo, hi);
                    let first = chunk_ids[0];
                    let last = *chunk_ids.last().expect("at least one chunk");
                    let nx = (last.x - first.x + 1) as usize * cells + 1;
                    let ny = (last.y - first.y + 1) as usize * cells + 1;
                    let origin: Local = grid.origin(first);
                    let loaded = tm_elevation::load(
                        &elevation,
                        cache,
                        &projection,
                        origin,
                        settings.terrain_spacing_m,
                        nx,
                        ny,
                    )?;
                    if loaded.filled > 0 {
                        tracing::info!(samples = loaded.filled, "filled elevation gaps");
                    }
                    credits.add(loaded.source);
                    let px = (grid.size / GROUND_TEXEL_M).round() as usize;
                    let spec = ground::Spec {
                        origin,
                        spacing: GROUND_TEXEL_M,
                        nx: (last.x - first.x + 1) as usize * px,
                        ny: (last.y - first.y + 1) as usize * px,
                    };
                    let t0 = std::time::Instant::now();
                    let mut g = ground::classify(m, spec);
                    tracing::debug!(ms = t0.elapsed().as_millis() as u64, "classify");
                    let mut h = loaded.heightfield;
                    // Water levels and road profiles from the original terrain.
                    let water = settings.water.then(|| {
                        let wp = tm_geom::water::waterway_profiles(&m.lines, &h);
                        let areas = tm_geom::water::water_areas(m, &wp, &h);
                        (wp, areas)
                    });
                    tracing::debug!(ms = t0.elapsed().as_millis() as u64, "water levels");
                    if settings.roads {
                        let (nh, rp) = tm_geom::road::road_profiles(&m.roads, &h);
                        let rails = tm_geom::road::rail_profiles(m, &h);
                        let cs = tm_geom::road::corridors(&m.roads, &rp, &rails);
                        tm_geom::road::conform(&mut h, &cs);
                        road_data = Some((nh, rp, rails));
                    }
                    tracing::debug!(ms = t0.elapsed().as_millis() as u64, "roads conformed");
                    if let Some((wp, areas)) = water {
                        let idx = tm_geom::water::SurfaceIndex::new(&wp);
                        tm_geom::road::conform(&mut h, &tm_geom::water::corridors(&m.lines, &wp));
                        tm_geom::water::carve_areas(&mut h, &areas, &idx);
                        water_data = Some((wp, areas, idx));
                    }
                    tracing::debug!(ms = t0.elapsed().as_millis() as u64, "water carved");
                    ground::rock_on_slopes(&mut g, &h, 40.0);
                    tracing::debug!(ms = t0.elapsed().as_millis() as u64, "rock");
                    if settings.vegetation {
                        instances = tm_geom::vegetation::place(m, &g, &h);
                    }
                    tracing::debug!(ms = t0.elapsed().as_millis() as u64, "vegetation placed");
                    ground_grid = Some(g);
                    hf = Some(h);
                }
                Stage::Chunks => {
                    let h = hf.as_ref().expect("ground built");
                    let rtin = Rtin::new(cells + 1);
                    let first = chunk_ids[0];
                    let g = ground_grid.as_ref().expect("ground classified");
                    let px = g.spec.nx / ((chunk_ids.last().expect("chunks").x - first.x + 1) as usize);
                    let built: Vec<(Mesh, Vec<u8>)> = chunk_ids
                        .par_iter()
                        .map(|id| {
                            (
                                terrain::chunk_mesh(h, &rtin, &grid, first, *id, max_error),
                                ground::chunk_texture(g, &grid, first, *id, px, settings.seed),
                            )
                        })
                        .collect();
                    tex_px = px as u32;
                    (meshes, textures) = built.into_iter().unzip();
                    if let Some((nh, rp, rails)) = &road_data {
                        let m = map.as_ref().expect("map built");
                        road_parts = tm_geom::road::meshes(m, nh, rp, rails, h, &grid, &chunk_ids);
                    }
                    if let Some((wp, areas, idx)) = &water_data {
                        let m = map.as_ref().expect("map built");
                        water_parts = tm_geom::water::meshes(m, areas, wp, idx, &grid, &chunk_ids);
                    }
                    vegetation_parts = tm_geom::vegetation::meshes(&instances, &grid, &chunk_ids);
                    if settings.buildings && settings.profile != Profile::Blender {
                        let m = map.as_ref().expect("map built");
                        collision_parts = tm_geom::building::collision_boxes(&m.buildings, h, &grid, &chunk_ids);
                    }
                    if settings.buildings {
                        let m = map.as_ref().expect("map built");
                        building_parts = tm_geom::building::per_chunk(&m.buildings, h, &grid, &chunk_ids);
                    }
                }
                Stage::Export => {
                    let mut glb = GlbBuilder::new();
                    let mut mats = Materials::default();
                    let root = glb.add_node("terramesh_level", None, [0.0; 3], None);
                    let mut chunks_json = Vec::new();
                    for ((id, mesh), tex) in chunk_ids.iter().zip(&meshes).zip(&textures) {
                        let o = grid.origin(*id);
                        let name = format!("chunk_{}_{}", id.x, id.y);
                        let node = glb.add_node(&name, None, [o.x, 0.0, -o.y], Some(root));
                        let t = glb.add_texture_rgb(&format!("{name}_ground"), tex, tex_px, tex_px);
                        let mut mat = MaterialDesc::matte(&format!("{name}_ground"), [1.0, 1.0, 1.0, 1.0]);
                        mat.texture = Some(t);
                        let mat = glb.add_material(&mat);
                        let m = glb.add_mesh(&format!("{name}_terrain"), mesh, mat);
                        // Godot builds a static trimesh body from the `-col` suffix.
                        let terrain_node = if settings.profile == Profile::Godot { "terrain-col" } else { "terrain" };
                        glb.add_node(terrain_node, m, [0.0; 3], Some(node));
                        if let Some(boxes) = collision_parts.get(id) {
                            let cmat = mats.collision(&mut glb);
                            match settings.profile {
                                Profile::Godot | Profile::Unity => {
                                    let mut all = Mesh::default();
                                    for b in boxes {
                                        all.append(b);
                                    }
                                    let cm = glb.add_mesh(&format!("{name}_building_collision"), &all, cmat);
                                    let n = if settings.profile == Profile::Godot {
                                        "buildings-colonly".to_string()
                                    } else {
                                        format!("{name}_collision")
                                    };
                                    glb.add_node(&n, cm, [0.0; 3], Some(node));
                                }
                                Profile::Unreal => {
                                    for (k, b) in boxes.iter().enumerate() {
                                        let n = format!("UCX_{name}_buildings_{k:02}");
                                        let cm = glb.add_mesh(&n, b, cmat);
                                        glb.add_node(&n, cm, [0.0; 3], Some(node));
                                    }
                                }
                                Profile::Blender => {}
                            }
                        }
                        let mut road_tris = 0;
                        if let Some(parts) = road_parts.get(id) {
                            let list: Vec<(&Mesh, usize)> =
                                parts.iter().map(|(k, m)| (m, mats.road(&mut glb, *k))).collect();
                            road_tris = parts.iter().map(|(_, m)| m.triangle_count()).sum::<usize>();
                            let rm = glb.add_mesh_multi(&format!("{name}_roads"), &list);
                            glb.add_node("roads", rm, [0.0; 3], Some(node));
                        }
                        if let Some(wm) = water_parts.get(id) {
                            let mat = mats.water(&mut glb);
                            let m = glb.add_mesh(&format!("{name}_water"), wm, mat);
                            glb.add_node("water", m, [0.0; 3], Some(node));
                        }
                        let mut vegetation_tris = 0;
                        if let Some(vm) = vegetation_parts.get(id) {
                            vegetation_tris = vm.triangle_count();
                            let mat = mats.vegetation(&mut glb);
                            let m = glb.add_mesh(&format!("{name}_vegetation"), vm, mat);
                            glb.add_node("vegetation", m, [0.0; 3], Some(node));
                        }
                        let mut building_tris = 0;
                        if let Some(parts) = building_parts.get(id) {
                            let list: Vec<(&Mesh, usize)> =
                                parts.iter().map(|(k, m)| (m, mats.get(&mut glb, *k))).collect();
                            building_tris = parts.iter().map(|(_, m)| m.triangle_count()).sum::<usize>();
                            let bm = glb.add_mesh_multi(&format!("{name}_buildings"), &list);
                            glb.add_node("buildings", bm, [0.0; 3], Some(node));
                        }
                        chunks_json.push(serde_json::json!({
                            "id": [id.x, id.y],
                            "origin": [o.x, o.y],
                            "terrain_triangles": mesh.triangle_count(),
                            "building_triangles": building_tris,
                            "road_triangles": road_tris,
                            "vegetation_triangles": vegetation_tris,
                        }));
                    }
                    let generator = format!("terramesh {}", env!("CARGO_PKG_VERSION"));
                    // The GLB write is I/O bound and single-threaded: build the
                    // terrain files alongside it.
                    let (written, extras) = rayon::join(
                        || glb.write(&args.out.join("level.glb"), &generator, &credits.short()),
                        || {
                            terrain_extras(
                                &args.out,
                                settings.profile,
                                hf.as_ref().expect("ground built"),
                                ground_grid.as_ref().expect("ground classified"),
                                (chunk_ids.last().expect("chunks").x - chunk_ids[0].x + 1) as f64 * grid.size,
                                (chunk_ids.last().expect("chunks").y - chunk_ids[0].y + 1) as f64 * grid.size,
                            )
                        },
                    );
                    written?;
                    let extras = extras?;
                    let (hmin, hmax) = hf.as_ref().map(|h| h.min_max()).unwrap_or((0.0, 0.0));
                    let manifest = serde_json::json!({
                        "generator": generator,
                        "bbox": bbox,
                        "projection": projection,
                        "settings": settings,
                        "axes": "glTF: +x east, +y up, -z north; chunk origin = south-west corner",
                        "height_range": [hmin, hmax],
                        "chunk_size": grid.size,
                        "chunks": chunks_json,
                        "files": {"level": "level.glb", "instances": "instances.json"},
                    });
                    std::fs::write(
                        args.out.join("manifest.json"),
                        serde_json::to_vec_pretty(&manifest)?,
                    )?;
                    std::fs::write(args.out.join("CREDITS.txt"), credits.text())?;
                    std::fs::write(args.out.join("IMPORT.txt"), import_text(settings.profile, &extras))?;
                    // Instances for engines that place their own models: glTF axes,
                    // relative to the level origin, grouped by kind.
                    let mut by_kind: std::collections::BTreeMap<String, Vec<[f64; 5]>> = Default::default();
                    for i in &instances {
                        let k = serde_json::to_value(i.kind)?.as_str().unwrap_or("other").to_string();
                        let r = |v: f64| (v * 100.0).round() / 100.0;
                        by_kind.entry(k).or_default().push([r(i.x), r(i.z), r(-i.y), r(i.yaw), r(i.scale)]);
                    }
                    let inst = serde_json::json!({
                        "format": "per kind: [x, y, z, yaw_radians, scale] in glTF axes (+y up, -z north), metres from the level origin",
                        "count": instances.len(),
                        "instances": by_kind,
                    });
                    std::fs::write(args.out.join("instances.json"), serde_json::to_vec(&inst)?)?;
                    if args.debug {
                        let m = map.as_ref().expect("map built");
                        let dir = args.out.join("debug");
                        std::fs::create_dir_all(&dir)?;
                        let (lo, hi) = m.local_extent();
                        let js: Vec<_> = m
                            .roads
                            .nodes
                            .iter()
                            .filter(|n| n.degree >= 3)
                            .filter(|n| n.pos.x > lo.x && n.pos.x < hi.x && n.pos.y > lo.y && n.pos.y < hi.y)
                            .map(|n| serde_json::json!({"x": n.pos.x, "y": n.pos.y, "degree": n.degree}))
                            .collect();
                        std::fs::write(dir.join("junctions.json"), serde_json::to_vec(&js)?)?;
                    }
                }
            }
            Ok(())
        })?;
    }

    if let Some(m) = &map {
        println!("{}", m.summary());
    }
    let tris: usize = meshes.iter().map(Mesh::triangle_count).sum();
    let btris: usize = building_parts
        .values()
        .flatten()
        .map(|(_, m)| m.triangle_count())
        .sum();
    println!(
        "{} chunks, {} terrain triangles, {} building triangles, {} road triangles",
        chunk_ids.len(),
        tris,
        btris,
        road_parts
            .values()
            .flatten()
            .map(|(_, m)| m.triangle_count())
            .sum::<usize>()
    );
    if args.benchmark {
        eprint!("{}", timings.table());
    }
    if let Some(p) = args.benchmark_json {
        std::fs::write(&p, serde_json::to_vec_pretty(&timings)?)
            .with_context(|| format!("writing {}", p.display()))?;
    }
    println!("wrote {}", args.out.display());
    Ok(())
}
