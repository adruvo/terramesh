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
    /// Chunk size in metres.
    #[arg(long, default_value_t = 256.0)]
    chunk_size: f64,
    /// Seed for random choices.
    #[arg(long, default_value_t = 0)]
    seed: u64,
    /// Print per-stage timings and peak memory.
    #[arg(long)]
    benchmark: bool,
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

fn generate(args: GenerateArgs, cache: &Cache) -> Result<()> {
    let settings = Settings {
        profile: args.profile,
        quality: Quality::Normal,
        chunk_size: args.chunk_size,
        seed: args.seed,
        buffer_m: args.input.buffer,
        ..Settings::default()
    };
    settings.validate()?;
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

    // Ground, Chunks and the meshes in Export are filled in by M2-M7.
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
                    map = Some(tm_mapdata::build(
                        osm.as_ref().expect("parsed"),
                        bbox,
                        settings.buffer_m,
                        &style,
                    ));
                }
                Stage::Export => {
                    let manifest = serde_json::json!({
                        "generator": format!("terramesh {}", env!("CARGO_PKG_VERSION")),
                        "bbox": bbox,
                        "projection": projection,
                        "settings": settings,
                        "chunks": [],
                    });
                    std::fs::write(
                        args.out.join("manifest.json"),
                        serde_json::to_vec_pretty(&manifest)?,
                    )?;
                    std::fs::write(args.out.join("CREDITS.txt"), credits.text())?;
                }
                _ => {}
            }
            Ok(())
        })?;
    }

    if let Some(m) = &map {
        println!("{}", m.summary());
    }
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
