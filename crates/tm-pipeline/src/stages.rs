/// The fixed pipeline stages, in execution order (see `docs/architecture.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Acquire,
    Parse,
    MapData,
    Ground,
    Chunks,
    Export,
}

impl Stage {
    pub const ALL: [Stage; 6] = [
        Stage::Acquire,
        Stage::Parse,
        Stage::MapData,
        Stage::Ground,
        Stage::Chunks,
        Stage::Export,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Stage::Acquire => "acquire",
            Stage::Parse => "parse",
            Stage::MapData => "mapdata",
            Stage::Ground => "ground",
            Stage::Chunks => "chunks",
            Stage::Export => "export",
        }
    }
}
