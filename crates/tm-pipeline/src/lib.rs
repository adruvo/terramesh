//! Pipeline orchestration: runs the stages in order and records how long each
//! took and how much memory the process used. Every later stage reports
//! through [`Timings`], which feeds `terramesh --benchmark` and the CI
//! benchmark comparison.

mod memory;
pub mod stages;

use std::time::Instant;

use serde::{Deserialize, Serialize};

pub use memory::peak_rss_bytes;
pub use stages::Stage;

/// Timing and memory of one finished stage.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StageTiming {
    pub stage: String,
    pub millis: f64,
    /// Process peak resident memory after the stage, bytes (0 if unknown).
    pub peak_rss: u64,
}

/// Collected timings of one run.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Timings {
    pub stages: Vec<StageTiming>,
}

impl Timings {
    /// Time a closure as one stage.
    pub fn measure<T>(&mut self, stage: Stage, f: impl FnOnce() -> T) -> T {
        let _span = tracing::info_span!("stage", name = stage.name()).entered();
        let start = Instant::now();
        let out = f();
        let millis = start.elapsed().as_secs_f64() * 1000.0;
        tracing::info!(stage = stage.name(), millis, "stage finished");
        self.stages.push(StageTiming {
            stage: stage.name().to_string(),
            millis,
            peak_rss: peak_rss_bytes(),
        });
        out
    }

    pub fn total_millis(&self) -> f64 {
        self.stages.iter().map(|s| s.millis).sum()
    }

    pub fn peak_rss(&self) -> u64 {
        self.stages.iter().map(|s| s.peak_rss).max().unwrap_or(0)
    }

    /// Human-readable table.
    pub fn table(&self) -> String {
        let mut s = format!("{:<12} {:>12} {:>14}\n", "stage", "time (ms)", "peak RAM (MB)");
        for t in &self.stages {
            s.push_str(&format!(
                "{:<12} {:>12.1} {:>14.1}\n",
                t.stage,
                t.millis,
                t.peak_rss as f64 / 1_048_576.0
            ));
        }
        s.push_str(&format!(
            "{:<12} {:>12.1} {:>14.1}\n",
            "total",
            self.total_millis(),
            self.peak_rss() as f64 / 1_048_576.0
        ));
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_stages() {
        let mut t = Timings::default();
        let v = t.measure(Stage::Acquire, || 41 + 1);
        assert_eq!(v, 42);
        t.measure(Stage::Parse, || ());
        assert_eq!(t.stages.len(), 2);
        assert!(t.table().contains("acquire"));
        assert!(t.table().contains("total"));
    }
}
