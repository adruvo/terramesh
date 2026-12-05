//! Terramesh command line.

use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use tm_cache::Cache;
use tm_core::settings::{Profile, Quality};
use tm_core::{Bbox, Credits, DataSource, Projection, Settings};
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
    /// Inspect or clear the cache.
    Cache {
        #[command(subcommand)]
        action: CacheAction,
    },
}

#[derive(clap::Args)]
struct GenerateArgs {
    /// Area as min_lon,min_lat,max_lon,max_lat (WGS84 degrees).
    #[arg(long, allow_hyphen_values = true)]
    bbox: Bbox,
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

fn generate(args: GenerateArgs, _cache: &Cache) -> Result<()> {
    let settings = Settings {
        profile: args.profile,
        quality: Quality::Normal,
        chunk_size: args.chunk_size,
        seed: args.seed,
        ..Settings::default()
    };
    settings.validate()?;
    std::fs::create_dir_all(&args.out).with_context(|| format!("creating {}", args.out.display()))?;

    let projection = Projection::centered(args.bbox.center());
    let mut credits = Credits::default();
    let mut timings = Timings::default();

    // Stages are filled in by milestones M1-M7; M0 runs the skeleton so the
    // benchmark harness and CI comparison work from the first day.
    for stage in Stage::ALL {
        timings.measure(stage, || -> Result<()> {
            match stage {
                Stage::Acquire => credits.add(DataSource::OpenStreetMap),
                Stage::Export => {
                    let manifest = serde_json::json!({
                        "generator": format!("terramesh {}", env!("CARGO_PKG_VERSION")),
                        "bbox": args.bbox,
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
