//! Terramesh command line.

mod colours;
mod dsm;
mod fields;
mod ftw;
mod geoparquet;
mod hfd;
mod lod2;
mod measure;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use tm_cache::Cache;
use tm_core::settings::{Profile, Quality};
use tm_core::{Bbox, Credits, DataSource, Projection, Settings};
use tm_mapdata::{MapData, Style};
use tm_osm::OsmData;
use tm_pipeline::{Stage, Timings};

mod level;

// mimalloc (MIT): faster than the system allocator for the many small
// allocations of mesh building; see ADR 0009 for the measurement.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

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
    /// List the data sources an area uses, or all of them (ADR 0028).
    Sources(SourcesArgs),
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
struct SourcesArgs {
    /// Area as min_lon,min_lat,max_lon,max_lat; without it every source is listed.
    #[arg(long, allow_hyphen_values = true)]
    bbox: Option<Bbox>,
    /// Also contact each listed source's server.
    #[arg(long)]
    check: bool,
    /// Print the coverage page (docs/coverage.md) instead.
    #[arg(long, conflicts_with_all = ["bbox", "check"])]
    markdown: bool,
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
    /// Local elevation GeoTIFF(s) in lon/lat; overrides --elevation.
    #[arg(long)]
    dem: Vec<PathBuf>,
    /// Local surface model GeoTIFF (DSM, e.g. national lidar) for measured
    /// building heights: UTM, ETRS89-TM, S-JTSK Krovak or lon/lat (ADR 0021).
    #[arg(long)]
    surface_model: Option<PathBuf>,
    /// EPSG code of --surface-model when the file does not carry one.
    #[arg(long)]
    surface_epsg: Option<u32>,
    /// Elevation source: mapterhorn (national terrain models where published,
    /// Copernicus GLO-30 elsewhere) or copernicus (GLO-30 only).
    #[arg(long, default_value = "mapterhorn")]
    elevation: ElevationSource,
    /// Place trees where a canopy height model (Meta/WRI CHMv2, about 1 m) sees
    /// them, with their measured heights; --canopy false uses random fill of
    /// mapped forests and parks. Off automatically with --dem.
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
    canopy: bool,
    /// Ground under areas OSM does not map from ESA WorldCover 10 m satellite
    /// land cover; --landcover false leaves it grass. Off automatically with --dem.
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
    landcover: bool,
    /// Seed for random choices.
    #[arg(long, default_value_t = 0)]
    seed: u64,
    /// Print per-stage timings and peak memory.
    #[arg(long)]
    benchmark: bool,
    /// Also write debug data (junction positions, trees for tools/fidelity) into <out>/debug/.
    #[arg(long)]
    debug: bool,
    /// Write timings as JSON to this file (for CI comparison).
    #[arg(long)]
    benchmark_json: Option<PathBuf>,
    /// Split the output into GLB tiles of N x N chunks; default: one file up to
    /// 576 chunks, 16 x 16 chunk tiles above that. 0 forces one file.
    #[arg(long)]
    tile_chunks: Option<u32>,
    /// Print progress events as JSON lines on stdout (used by the desktop app).
    #[arg(long)]
    progress: bool,
    /// Trees and props as GPU instances (EXT_mesh_gpu_instancing): auto, on, off.
    /// auto = on for unity and blender (their importers support it), off for
    /// godot (the Godot plugin turns it on and builds MultiMeshes) and unreal.
    #[arg(long, default_value = "auto")]
    instancing: Instancing,
    /// Surface textures: cc0 = bundled CC0 photo materials (ambientCG) for roads,
    /// paving, gravel, concrete and roofs; procedural = generated ones only.
    #[arg(long, value_enum, default_value_t = Textures::Cc0)]
    textures: Textures,
    /// Roof colours: ortho = measured from an open national orthophoto where one
    /// exists (SK, CZ, AT, CH, NL, FR, ES; only the colours are kept, ADR 0022),
    /// defaults = tags and the style palette. Off with --dem.
    #[arg(long, value_enum, default_value_t = Colours::Ortho)]
    colours: Colours,
    /// Buildings: surveyed = real roofs and walls from an open LoD2 dataset where
    /// one covers the area (NL: 3DBAG, ADR 0024), osm = extruded OSM footprints.
    /// Off with --dem.
    #[arg(long, value_enum, default_value_t = BuildingSource::Surveyed)]
    buildings: BuildingSource,
    /// Fields: surveyed = real parcels and crops from an open register where one
    /// covers the area (AT: INVEKOS, ADR 0026), elsewhere predicted field
    /// boundaries without crops (Fields of The World, ADR 0029); osm = OSM landuse
    /// only. Off with --dem.
    #[arg(long, value_enum, default_value_t = BuildingSource::Surveyed)]
    fields: BuildingSource,
    /// Building heights: surveyed = measured from an open national lidar surface
    /// model downloaded for the area where one covers it (ADR 0030, see
    /// `terramesh sources`), osm = tags and style defaults. A `--surface-model`
    /// file wins. Off with --dem.
    #[arg(long, value_enum, default_value_t = BuildingSource::Surveyed)]
    heights: BuildingSource,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
enum BuildingSource {
    Surveyed,
    Osm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
enum Colours {
    Ortho,
    Defaults,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
enum Textures {
    Cc0,
    Procedural,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum ElevationSource {
    Mapterhorn,
    Copernicus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum Instancing {
    Auto,
    On,
    Off,
}

impl Instancing {
    fn enabled(self, profile: Profile) -> bool {
        match self {
            Instancing::On => true,
            Instancing::Off => false,
            Instancing::Auto => matches!(profile, Profile::Unity | Profile::Blender),
        }
    }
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
        Command::Sources(args) => sources(&args),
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

/// Bump when the extraction or `OsmData` changes, so old cache entries are ignored.
// 2: turn lanes, overtaking, lane markings, kerbs, shelters and bus platforms kept (ADR 0025).
const EXTRACT_CACHE_VERSION: &str = "osm-extract-2";

fn parse(src: Source, read_box: Bbox, cache: &Cache) -> Result<OsmData> {
    Ok(match src {
        Source::Pbf(p) => {
            // Derived-data cache: the same file and area give the same extract (ADR 0009).
            let meta = std::fs::metadata(&p)?;
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let abs = std::fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
            let key = tm_cache::key(&[
                EXTRACT_CACHE_VERSION.as_bytes(),
                abs.to_string_lossy().as_bytes(),
                &meta.len().to_le_bytes(),
                &mtime.to_le_bytes(),
                read_box.to_string().as_bytes(),
            ]);
            if let Some(d) = cache.get_derived::<OsmData>("osm", &key) {
                tracing::info!("OSM extract from cache");
                return Ok(d);
            }
            let d = tm_osm::read::extract_bbox(&p, read_box)?;
            if let Err(e) = cache.put_derived("osm", &key, &d) {
                tracing::warn!(error = %e, "could not cache the OSM extract");
            }
            d
        }
        Source::Data(d) => *d,
    })
}

/// GeoJSON of the map model with the resolved roof colour per building mass
/// (same order as the building features), for tools/fidelity.
fn map_geojson(map: &tm_mapdata::MapData) -> serde_json::Value {
    let mut gj = tm_mapdata::geojson::to_geojson(map);
    let colours: Vec<String> = map
        .buildings
        .iter()
        .flat_map(|b| {
            b.masses
                .iter()
                .map(move |m| tm_geom::building::roof_colour(b.osm_id, m))
        })
        .map(|[r, g, b]| format!("#{r:02x}{g:02x}{b:02x}"))
        .collect();
    if let Some(fs) = gj["features"].as_array_mut() {
        let buildings = fs.iter_mut().filter(|f| f["properties"]["layer"] == "building");
        for (f, c) in buildings.zip(&colours) {
            f["properties"]["roof_colour"] = c.clone().into();
        }
    }
    gj
}

fn sources(args: &SourcesArgs) -> anyhow::Result<()> {
    use tm_core::sources::{Match, SOURCES};
    if args.markdown {
        print!("{}", tm_core::sources::coverage_markdown());
        return Ok(());
    }
    let mut list: Vec<_> = SOURCES.iter().collect();
    list.sort_by_key(|s| s.kind);
    for s in list {
        let state = match &args.bbox {
            None => "",
            Some(b) if !s.covers(b) => continue,
            Some(_) if !s.has_keys() => "skipped: needs keys",
            Some(b)
                if s.matching == Match::Centre
                    && tm_core::sources::for_area(s.kind, b).first().map(|f| f.id) != Some(s.id) =>
            {
                "not used: an earlier source covers the centre"
            }
            Some(_) => "used",
        };
        let why = match s.matching {
            Match::Global => "everywhere",
            Match::Contains => "area inside its box",
            Match::Centre => "area centre inside its box",
            Match::Overlaps => "area overlaps its box",
        };
        let mut line = format!("{:<15} {:<20} {:<45} {}", s.kind.label(), s.id, s.name, s.region);
        if !state.is_empty() {
            line += &format!("  [{state}; {why}]");
        }
        if args.check {
            line += &match tm_cache::reachable(s.host) {
                Ok(code) => format!("  {} up (HTTP {code})", s.host),
                Err(e) => format!("  {} DOWN ({e})", s.host),
            };
        }
        println!("{line}");
    }
    Ok(())
}

fn inspect(args: InspectArgs, cache: &Cache) -> Result<()> {
    let style = load_style(args.input.style.as_deref())?;
    let read_box = args.input.bbox.buffered(args.input.buffer);
    let osm = parse(acquire(&args.input, cache, read_box)?, read_box, cache)?;
    let map = tm_mapdata::build(&osm, args.input.bbox, args.input.buffer, &style);
    let gj = map_geojson(&map);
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
    textures: std::collections::BTreeMap<tm_export::textures::Kind, TextureSet>,
    materials: std::collections::BTreeMap<tm_geom::building::MatKey, usize>,
    roads: std::collections::BTreeMap<tm_geom::road::RoadMat, usize>,
    water: Option<usize>,
    vegetation: Option<usize>,
    collision: Option<usize>,
    /// Use the bundled CC0 photo textures where there is one.
    cc0: bool,
}

/// Texture indices of one procedural PBR texture set in the GLB.
#[derive(Clone, Copy)]
struct TextureSet {
    albedo: usize,
    normal: usize,
    metallic_roughness: usize,
}

impl TextureSet {
    fn apply(self, desc: &mut tm_export::MaterialDesc) {
        desc.texture = Some(self.albedo);
        desc.normal_texture = Some(self.normal);
        desc.metallic_roughness_texture = Some(self.metallic_roughness);
    }
}

impl Materials {
    /// Add the albedo, normal and metallic-roughness textures of `kind` once per export.
    fn texture_set(
        &mut self,
        glb: &mut tm_export::GlbBuilder,
        name: &str,
        kind: tm_export::textures::Kind,
    ) -> TextureSet {
        use tm_export::textures as tx;
        let cc0 = self.cc0;
        *self.textures.entry(kind).or_insert_with(|| {
            if let Some([albedo, normal, mr]) = cc0.then(|| tx::cc0(kind)).flatten() {
                return TextureSet {
                    albedo: glb.add_texture_jpeg(name, albedo),
                    normal: glb.add_texture_jpeg(&format!("{name}_normal"), normal),
                    metallic_roughness: glb.add_texture_jpeg(&format!("{name}_mr"), mr),
                };
            }
            let [albedo, normal, mr] = &tx::pbr(kind).png;
            TextureSet {
                albedo: glb.add_texture_png(name, albedo, true),
                normal: glb.add_texture_png(&format!("{name}_normal"), normal, true),
                metallic_roughness: glb.add_texture_png(&format!("{name}_mr"), mr, true),
            }
        })
    }

    fn get(&mut self, glb: &mut tm_export::GlbBuilder, key: tm_geom::building::MatKey) -> usize {
        use tm_export::textures as tx;
        use tm_geom::building::{FacadeStyle, MatKey, RoofStyle};
        if let Some(m) = self.materials.get(&key) {
            return *m;
        }
        let (name, colour, kind) = match key {
            MatKey::Facade(FacadeStyle::Residential, c) => {
                ("facade_residential", c, tx::Kind::FacadeResidential)
            }
            MatKey::Facade(FacadeStyle::Commercial, c) => {
                ("facade_commercial", c, tx::Kind::FacadeCommercial)
            }
            MatKey::Facade(FacadeStyle::Industrial, c) => {
                ("facade_industrial", c, tx::Kind::FacadeIndustrial)
            }
            MatKey::Facade(FacadeStyle::Stone, c) => ("facade_stone", c, tx::Kind::FacadeStone),
            MatKey::Roof(RoofStyle::Tiles, c) => ("roof_tiles", c, tx::Kind::RoofTiles),
            MatKey::Roof(RoofStyle::Flat, c) => ("roof_flat", c, tx::Kind::RoofFlat),
            MatKey::Facade(FacadeStyle::Shop, c) => ("facade_shop", c, tx::Kind::FacadeShop),
            MatKey::Facade(FacadeStyle::Panel, c) => ("facade_panel", c, tx::Kind::FacadePanel),
            MatKey::Facade(FacadeStyle::Glass, c) => ("facade_glass", c, tx::Kind::FacadeGlass),
            MatKey::Roof(RoofStyle::Metal, c) => ("roof_metal", c, tx::Kind::RoofMetal),
            MatKey::Roof(RoofStyle::Slate, c) => ("roof_slate", c, tx::Kind::RoofSlate),
        };
        let set = self.texture_set(glb, name, kind);
        // The bundled roof textures are grey with a mean below 1: divide by it so
        // the roof shows the intended (tagged, photo or palette) colour (ADR 0022).
        let mean = match kind {
            tx::Kind::RoofTiles | tx::Kind::RoofSlate if self.cc0 => tx::cc0_mean_linear(kind),
            _ => 1.0,
        };
        let lin = colour.map(|v| {
            let c = v as f32 / 255.0;
            let l = if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            };
            (l / mean).min(1.0)
        });
        let mut desc = tm_export::MaterialDesc::matte(
            &format!("{name}_{:02x}{:02x}{:02x}", colour[0], colour[1], colour[2]),
            [lin[0], lin[1], lin[2], 1.0],
        );
        set.apply(&mut desc);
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
        let (name, colour, kind) = match key {
            RoadMat::Lanes => ("road_lanes", [1.0; 3], tx::Kind::Lanes),
            RoadMat::Asphalt => ("road_asphalt", [1.0; 3], tx::Kind::Asphalt),
            RoadMat::Paving => (
                "road_paving",
                if self.cc0 { [1.0; 3] } else { [0.95, 0.9, 0.85] },
                tx::Kind::Paving,
            ),
            RoadMat::Gravel => ("road_gravel", [1.0; 3], tx::Kind::Gravel),
            RoadMat::Sidewalk => ("sidewalk", [1.0; 3], tx::Kind::Sidewalk),
            RoadMat::Concrete => ("concrete", [1.0; 3], tx::Kind::Concrete),
            RoadMat::Rail => ("rail", [1.0; 3], tx::Kind::Rail),
            RoadMat::Zebra => ("zebra", [1.0; 3], tx::Kind::Zebra),
            RoadMat::Wall => ("barrier_wall", [0.8, 0.74, 0.64], tx::Kind::Concrete),
            RoadMat::Fence => ("barrier_fence", [0.2, 0.21, 0.22], tx::Kind::Concrete),
            RoadMat::Hedge => ("barrier_hedge", [0.16, 0.3, 0.1], tx::Kind::Gravel),
            RoadMat::Dark => ("tunnel_dark", [0.03, 0.03, 0.035], tx::Kind::Concrete),
        };
        let set = self.texture_set(glb, name, kind);
        let mut desc = tm_export::MaterialDesc::matte(name, [colour[0], colour[1], colour[2], 1.0]);
        set.apply(&mut desc);
        let id = glb.add_material(&desc);
        self.roads.insert(key, id);
        id
    }
}

impl Materials {
    fn water(&mut self, glb: &mut tm_export::GlbBuilder) -> usize {
        if let Some(w) = self.water {
            return w;
        }
        let set = self.texture_set(glb, "water", tm_export::textures::Kind::Water);
        let mut d = tm_export::MaterialDesc::matte("water", [0.16, 0.32, 0.42, 1.0]);
        set.apply(&mut d);
        let w = glb.add_material(&d);
        self.water = Some(w);
        w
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
            "Unreal 5: import level.glb (Interchange). `UCX_<mesh>_NN` nodes are convex collision parts for the building mesh of the same chunk (verify they attach; see docs/engines.md). For Landscape import terrain/height.png with the scale below.\n"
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
    use tm_core::{ChunkGrid, Heightfield, Local};
    use tm_geom::{ground, rtin::Rtin, terrain};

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
    // Procedural PBR textures are needed only at export: build them on a side
    // thread meanwhile (cached per process, so the result is the same either way).
    std::thread::spawn(tm_export::textures::prepare_all);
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
    let mut tex_px = 0u32;
    let mut road_data: Option<level::RoadData> = None;
    let mut water_data: Option<level::WaterData> = None;
    let mut instances: Vec<tm_geom::vegetation::Instance> = Vec::new();
    let mut parts: Option<level::Parts> = None;
    let mut chunk_entries: Vec<(serde_json::Value, level::Counts)> = Vec::new();
    let mut tile_files: Vec<serde_json::Value> = Vec::new();
    let generator = format!("terramesh {}", env!("CARGO_PKG_VERSION"));
    let elevation = if args.dem.is_empty() {
        match args.elevation {
            ElevationSource::Mapterhorn => tm_elevation::Source::Mapterhorn,
            ElevationSource::Copernicus => tm_elevation::Source::Copernicus,
        }
    } else {
        tm_elevation::Source::Local(args.dem.clone())
    };

    let progress = args.progress;
    let emit = |v: serde_json::Value| {
        if progress {
            println!("{v}");
        }
    };
    for stage in Stage::ALL {
        emit(serde_json::json!({"event": "stage", "stage": stage.name(), "state": "start"}));
        let t_stage = std::time::Instant::now();
        timings.measure(stage, || -> Result<()> {
            match stage {
                Stage::Acquire => {
                    source = Some(acquire(&args.input, cache, read_box)?);
                    credits.add(DataSource::OpenStreetMap);
                }
                Stage::Parse => {
                    osm = Some(parse(source.take().expect("acquired"), read_box, cache)?);
                }
                Stage::MapData => {
                    let m = tm_mapdata::build(osm.as_ref().expect("parsed"), bbox, settings.buffer_m, &style);
                    osm = None;
                    map = Some(m);
                }
                Stage::Ground => {
                    let m = map.as_mut().expect("map built");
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
                    for s in loaded.sources {
                        credits.add(s);
                    }
                    if let Some(path) = &args.surface_model {
                        let window = bbox.buffered(settings.buffer_m);
                        let t_read = std::time::Instant::now();
                        match tm_elevation::surface::read_surface(path, &window, args.surface_epsg)? {
                            Some(s) => {
                                tracing::info!(ms = t_read.elapsed().as_millis() as u64, "surface model read");
                                let mm = map.as_mut().expect("map built");
                                let t_m = std::time::Instant::now();
                                let r = measure::building_heights(mm, &s, &loaded.heightfield, &projection);
                                tracing::info!(masses = r.masses, offset_m = r.offset_m, ms = t_m.elapsed().as_millis() as u64, "measured building heights");
                                credits.add(DataSource::Other {
                                    name: "Building heights".into(),
                                    attribution: format!("measured from the surface model {}", path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()),
                                });
                            }
                            None => tracing::warn!("surface model does not cover the area"),
                        }
                    } else if args.heights == BuildingSource::Surveyed && args.dem.is_empty() {
                        let window = bbox.buffered(settings.buffer_m);
                        let t_d = std::time::Instant::now();
                        let mm = map.as_mut().expect("map built");
                        if let Some(a) = dsm::apply(mm, cache, &bbox, &window, &loaded.heightfield, &projection) {
                            tracing::info!(source = a.source, tiles = a.tiles, masses = a.masses, offset_m = a.offset_m, ms = t_d.elapsed().as_millis() as u64, "measured building heights");
                            credits.add(dsm::credit(a.source));
                        }
                    }
                    if args.buildings == BuildingSource::Surveyed && args.dem.is_empty() {
                        let t_l = std::time::Instant::now();
                        let mm = map.as_mut().expect("map built");
                        if let Some(a) = lod2::apply(mm, cache, &bbox, &projection) {
                            tracing::info!(source = a.source.id(), surveyed = a.buildings, matched = a.matched, heights = a.heights, shift_x = a.shift.0, shift_y = a.shift.1, ms = t_l.elapsed().as_millis() as u64, "LoD2 buildings");
                            if a.matched > 0 {
                                credits.add(a.source.credit());
                            }
                        }
                    }
                    // Buildings in the buffer past the last chunk would float
                    // without terrain: cut them at the chunk edge (after heights and
                    // LoD2 are known, so a cut LoD2 building keeps its heights).
                    tm_geom::building::clip_to_chunks(
                        &mut map.as_mut().expect("map built").buildings,
                        &grid,
                        &chunk_ids,
                    );
                    if args.fields == BuildingSource::Surveyed && args.dem.is_empty() {
                        let t_f = std::time::Instant::now();
                        let mm = map.as_mut().expect("map built");
                        if let Some(a) = fields::apply(mm, cache, &bbox, &projection) {
                            tracing::info!(fields = a.fields, collection = %a.collection, ms = t_f.elapsed().as_millis() as u64, "surveyed field parcels");
                            credits.add(fields::credit());
                        } else if let Some(a) = hfd::apply(mm, cache, &bbox, &projection) {
                            tracing::info!(source = a.source, fields = a.fields, row_groups = a.row_groups, ms = t_f.elapsed().as_millis() as u64, "surveyed field parcels");
                            credits.add(hfd::credit(a.source));
                        } else if let Some(a) = ftw::apply(mm, cache, &bbox, &projection) {
                            tracing::info!(fields = a.fields, year = a.year, row_groups = a.row_groups, ms = t_f.elapsed().as_millis() as u64, "predicted field boundaries");
                            credits.add(ftw::credit());
                        }
                    }
                    if args.colours == Colours::Ortho && args.dem.is_empty() {
                        let t_c = std::time::Instant::now();
                        let mm = map.as_mut().expect("map built");
                        match colours::roof_colours(mm, cache, &bbox, &projection) {
                            Some(c) => {
                                tracing::info!(source = c.source.id, tiles = c.tiles, masses = c.masses, ms = t_c.elapsed().as_millis() as u64, "roof colours from orthophoto");
                                credits.add(c.source.credit());
                            }
                            None => tracing::info!("no open orthophoto for this area, roof colours from tags and style"),
                        }
                        let t_g = std::time::Instant::now();
                        let mm = map.as_mut().expect("map built");
                        if let Some(g) = colours::ground_colours(mm, cache, &bbox, &projection) {
                            tracing::info!(source = g.source.id, tiles = g.tiles, fields = g.fields, areas = g.areas, delta_e_before = g.delta_e_before, ms = t_g.elapsed().as_millis() as u64, "ground colours from orthophoto");
                        }
                    }
                    let m = map.as_ref().expect("map built");
                    let px = (grid.size / GROUND_TEXEL_M).round() as usize;
                    let spec = ground::Spec {
                        origin,
                        spacing: GROUND_TEXEL_M,
                        nx: (last.x - first.x + 1) as usize * px,
                        ny: (last.y - first.y + 1) as usize * px,
                    };
                    let t0 = std::time::Instant::now();
                    // Satellite land cover under what OSM does not map (ADR 0015).
                    let landcover = (args.landcover && args.dem.is_empty())
                        .then(|| {
                            match tm_landcover::worldcover::classes(cache, &bbox.buffered(settings.buffer_m)) {
                                Ok(c) => Some(c),
                                Err(e) => {
                                    tracing::warn!(error = %e, "WorldCover unavailable, unmapped ground stays grass");
                                    None
                                }
                            }
                        })
                        .flatten();
                    const BG: f64 = 4.0;
                    let (bw, bh) = (
                        (spec.nx as f64 * spec.spacing / BG).ceil() as usize + 1,
                        (spec.ny as f64 * spec.spacing / BG).ceil() as usize + 1,
                    );
                    let bg: Vec<Option<ground::Ground>> = match &landcover {
                        Some(c) => {
                            use rayon::prelude::*;
                            use tm_landcover::worldcover::Class;
                            let v: Vec<Option<ground::Ground>> = (0..bw * bh)
                                .into_par_iter()
                                .map(|i| {
                                    let p = Local::new(
                                        origin.x + (i % bw) as f64 * BG,
                                        origin.y + (i / bw) as f64 * BG,
                                    );
                                    let ll = projection.inverse(p);
                                    Some(match c.at(ll.lon, ll.lat)? {
                                        Class::Tree => ground::Ground::Forest,
                                        Class::Shrub => ground::Ground::Scrub,
                                        Class::Grass | Class::Moss => ground::Ground::Meadow,
                                        Class::Crop => ground::Ground::Farmland,
                                        Class::Built => ground::Ground::Urban,
                                        Class::Bare | Class::Snow => ground::Ground::Rock,
                                        Class::Wetland | Class::Mangrove => ground::Ground::Wetland,
                                        Class::Water => return None,
                                    })
                                })
                                .collect();
                            if v.iter().any(Option::is_some) {
                                credits.add(tm_landcover::worldcover::credit());
                            }
                            v
                        }
                        None => Vec::new(),
                    };
                    let background = |p: Local| -> Option<ground::Ground> {
                        if bg.is_empty() {
                            return None;
                        }
                        // Jitter by up to 3 m so the 10 m pixels do not show as squares.
                        let h = (p.x * 0.37).sin() * 1.7 + (p.y * 0.29).cos() * 1.3;
                        let ix = ((p.x + h - origin.x) / BG).round().clamp(0.0, (bw - 1) as f64) as usize;
                        let iy = ((p.y - h - origin.y) / BG).round().clamp(0.0, (bh - 1) as f64) as usize;
                        bg[iy * bw + ix]
                    };
                    let mut g = ground::classify(m, spec, &background);
                    tracing::debug!(ms = t0.elapsed().as_millis() as u64, "classify");
                    let mut h = loaded.heightfield;
                    if loaded.surface_model {
                        // GLO-30 sees the canopy: 16 m measured against 1 m LiDAR on the rural fixture (ADR 0014).
                        ground::remove_canopy(&mut h, &g, 16.0, 45.0);
                        tracing::debug!(ms = t0.elapsed().as_millis() as u64, "canopy removed");
                    }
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
                        let spokes = tm_geom::road::junction_spokes(&m.roads, &rp);
                        let mut cs = tm_geom::road::corridors(&m.roads, &rp, &rails);
                        cs.extend(spokes.iter().map(|p| tm_geom::road::Corridor {
                            profile: p,
                            half: 1.0,
                            shoulder: 4.0,
                            sink: tm_geom::road::CORRIDOR_SINK,
                            only_lower: false,
                        }));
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
                        // Measured trees (canopy height model), unless the input is a local
                        // file set (fixtures, offline use) or the data cannot be reached.
                        let canopy: Vec<tm_geom::vegetation::MeasuredTree> = if args.canopy && args.dem.is_empty() {
                            match tm_landcover::canopy::trees(cache, &bbox.buffered(settings.buffer_m)) {
                                Ok(t) => {
                                    if !t.is_empty() {
                                        credits.add(tm_landcover::canopy::credit());
                                    }
                                    // Leaf type per tree from the Copernicus HRL when keys are set (ADR 0023).
                                    let leaf = tm_landcover::s3::Credentials::cdse_from_env().and_then(|c| {
                                        match tm_landcover::leaftype::leaf_types(cache, &bbox.buffered(settings.buffer_m), &c) {
                                            Ok(l) => Some(l),
                                            Err(e) => {
                                                tracing::warn!(error = %e, "leaf type layer unavailable");
                                                None
                                            }
                                        }
                                    });
                                    if leaf.is_some() && !t.is_empty() {
                                        credits.add(tm_landcover::leaftype::credit());
                                    }
                                    t.iter()
                                        .map(|t| tm_geom::vegetation::MeasuredTree {
                                            pos: projection.forward(tm_core::LatLon { lat: t.lat, lon: t.lon }),
                                            height: t.height,
                                            crown: t.crown,
                                            conifer: leaf.as_ref().and_then(|l| l.at(t.lon, t.lat)).map(|l| l == tm_landcover::leaftype::Leaf::Coniferous),
                                        })
                                        .collect()
                                }
                                Err(e) => {
                                    tracing::warn!(error = %e, "canopy height unavailable, trees from map areas");
                                    Vec::new()
                                }
                            }
                        } else {
                            Vec::new()
                        };
                        tracing::debug!(ms = t0.elapsed().as_millis() as u64, trees = canopy.len(), "canopy trees");
                        // Surveyed city trees where a register covers the area (ADR 0023).
                        let register: Vec<tm_geom::vegetation::RegisterTree> = if args.dem.is_empty() {
                            match tm_landcover::registry::trees(cache, &bbox.buffered(settings.buffer_m)) {
                                Ok(r) => {
                                    if !r.is_empty() {
                                        for c in tm_landcover::registry::credits(&bbox) {
                                            credits.add(c);
                                        }
                                    }
                                    r.into_iter()
                                        .map(|t| tm_geom::vegetation::RegisterTree {
                                            pos: projection.forward(tm_core::LatLon { lat: t.lat, lon: t.lon }),
                                            genus: t.genus,
                                            height: t.height,
                                            crown: t.crown,
                                        })
                                        .collect()
                                }
                                Err(e) => {
                                    tracing::warn!(error = %e, "tree register unavailable");
                                    Vec::new()
                                }
                            }
                        } else {
                            Vec::new()
                        };
                        tracing::debug!(trees = register.len(), "register trees");
                        instances = tm_geom::vegetation::place(m, &g, &h, &canopy, &register);
                    }
                    tracing::debug!(ms = t0.elapsed().as_millis() as u64, "vegetation placed");
                    ground_grid = Some(g);
                    hf = Some(h);
                }
                Stage::Chunks => {
                    let h = hf.as_ref().expect("ground built");
                    let g = ground_grid.as_ref().expect("ground classified");
                    let first = chunk_ids[0];
                    let px = g.spec.nx / ((chunk_ids.last().expect("chunks").x - first.x + 1) as usize);
                    tex_px = px as u32;
                    let rtin = Rtin::new(cells + 1);
                    let inputs = level::Inputs {
                        map: map.as_ref().expect("map built"),
                        hf: h,
                        ground: g,
                        grid: &grid,
                        first,
                        tex_px: px,
                        rtin: &rtin,
                        max_error,
                        seed: settings.seed,
                        roads: road_data.as_ref(),
                        water: water_data.as_ref(),
                        instances: &instances,
                        buildings: settings.buildings,
                        profile: settings.profile,
                        instancing: args.instancing.enabled(settings.profile),
                        cc0: args.textures == Textures::Cc0,
                    };
                    let n = args
                        .tile_chunks
                        .unwrap_or_else(|| level::auto_tile_chunks(chunk_ids.len()));
                    let tiles = level::tiles(&chunk_ids, n);
                    if tiles.len() == 1 {
                        parts = Some(inputs.build(&chunk_ids));
                    } else {
                        // Large areas: build and write tile by tile so memory stays bounded.
                        std::fs::create_dir_all(args.out.join("tiles"))?;
                        // Write tile k while tile k + 1 is being built.
                        let mut pending: Option<(String, (i32, i32), level::Parts)> = None;
                        let mut flush = |done: Option<(String, (i32, i32), level::Parts)>| -> Result<()> {
                            if let Some((file, (tx, ty), p)) = done {
                                let path = args.out.join(&file);
                                let entries =
                                    level::write(&p, &grid, settings.profile, tex_px, &path, &generator, &credits.short())?;
                                let ids_json: Vec<[i32; 2]> = p.ids.iter().map(|i| [i.x, i.y]).collect();
                                tile_files.push(serde_json::json!({"file": file, "tile": [tx, ty], "chunks": ids_json}));
                                chunk_entries.extend(entries);
                            }
                            Ok(())
                        };
                        for (k, ((tx, ty), ids)) in tiles.iter().enumerate() {
                            emit(serde_json::json!({"event": "tile", "done": k, "total": tiles.len()}));
                            let done = pending.take();
                            let (written, built) = rayon::join(|| flush(done), || inputs.build(ids));
                            written?;
                            pending = Some((format!("tiles/tile_{tx}_{ty}.glb"), (*tx, *ty), built));
                        }
                        flush(pending.take())?;
                    }
                }
                Stage::Export => {
                    let single = parts.take();
                    // The GLB write is I/O bound and single-threaded: build the
                    // terrain files alongside it.
                    let (written, extras) = rayon::join(
                        || match &single {
                            Some(p) => level::write(
                                p,
                                &grid,
                                settings.profile,
                                tex_px,
                                &args.out.join("level.glb"),
                                &generator,
                                &credits.short(),
                            )
                            .map(Some),
                            None => Ok(None),
                        },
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
                    if let Some(e) = written? {
                        chunk_entries.extend(e);
                    }
                    drop(single);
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
                        "skipped": map.as_ref().map(|m| m.stats.clone()).unwrap_or_default(),
                        "provenance": provenance(map.as_ref(), &instances),
                        "chunks": chunk_entries.iter().map(|(j, _)| j).collect::<Vec<_>>(),
                        "files": if tile_files.is_empty() {
                            serde_json::json!({"level": "level.glb", "instances": "instances.json"})
                        } else {
                            serde_json::json!({"tiles": tile_files, "instances": "instances.json"})
                        },
                    });
                    std::fs::write(
                        args.out.join("manifest.json"),
                        serde_json::to_vec_pretty(&manifest)?,
                    )?;
                    std::fs::write(args.out.join("CREDITS.txt"), credits.text())?;
                    std::fs::write(args.out.join("IMPORT.txt"), import_text(settings.profile, &extras))?;
                    // Instances for engines that place their own models: glTF axes,
                    // relative to the level origin, grouped by kind.
                    let mut by_kind: std::collections::BTreeMap<String, Vec<[f64; 6]>> = Default::default();
                    for i in &instances {
                        let k = serde_json::to_value(i.kind)?.as_str().unwrap_or("other").to_string();
                        let r = |v: f64| (v * 100.0).round() / 100.0;
                        by_kind.entry(k).or_default().push([r(i.x), r(i.z), r(-i.y), r(i.yaw), r(i.scale), r(i.crown)]);
                    }
                    let inst = serde_json::json!({
                        "format": "per kind: [x, y, z, yaw_radians, scale, crown] in glTF axes (+y up, -z north), metres from the level origin; crown = extra horizontal scale (x and z) of the crown",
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
                        // Trees with position, height and source, for tools/fidelity.
                        let trees: Vec<_> = instances
                            .iter()
                            .filter(|i| i.kind.is_tree())
                            .map(|i| {
                                let ll = projection.inverse(tm_core::Local::new(i.x, i.y));
                                serde_json::json!({"lon": ll.lon, "lat": ll.lat, "x": i.x, "y": i.y,
                                    "height": (i.height() * 10.0).round() / 10.0, "crown": (i.crown_width() * 10.0).round() / 10.0, "kind": i.kind, "source": i.source})
                            })
                            .collect();
                        std::fs::write(dir.join("trees.json"), serde_json::to_vec(&trees)?)?;
                        std::fs::write(dir.join("map.geojson"), serde_json::to_vec(&map_geojson(m))?)?;
                    }
                }
            }
            Ok(())
        })?;
        emit(
            serde_json::json!({"event": "stage", "stage": stage.name(), "state": "done",
            "ms": t_stage.elapsed().as_millis() as u64}),
        );
    }

    if let Some(m) = &map {
        println!("{}", m.summary());
    }
    let sum = |f: fn(&level::Counts) -> usize| chunk_entries.iter().map(|(_, c)| f(c)).sum::<usize>();
    println!(
        "{} chunks, {} terrain triangles, {} building triangles, {} road triangles",
        chunk_ids.len(),
        sum(|c| c.terrain),
        sum(|c| c.buildings),
        sum(|c| c.roads)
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

/// Counts of values by where they came from (plan-fidelity.md M19): building
/// heights per mass and trees (position and height).
fn provenance(
    map: Option<&tm_mapdata::MapData>,
    instances: &[tm_geom::vegetation::Instance],
) -> serde_json::Value {
    use std::collections::BTreeMap;
    let mut heights: BTreeMap<tm_mapdata::Provenance, usize> = BTreeMap::new();
    for m in map
        .iter()
        .flat_map(|m| m.buildings.iter())
        .flat_map(|b| b.masses.iter())
    {
        *heights.entry(m.height_source).or_default() += 1;
    }
    let mut trees: BTreeMap<tm_mapdata::Provenance, usize> = BTreeMap::new();
    for i in instances.iter().filter(|i| i.kind.is_tree()) {
        *trees.entry(i.source).or_default() += 1;
    }
    let mut roofs: BTreeMap<tm_mapdata::Provenance, usize> = BTreeMap::new();
    for m in map
        .iter()
        .flat_map(|m| m.buildings.iter())
        .flat_map(|b| b.masses.iter())
    {
        *roofs.entry(m.roof.colour_source).or_default() += 1;
    }
    serde_json::json!({ "building_height": heights, "roof_colour": roofs, "trees": trees })
}
