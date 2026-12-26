//! A worker's run: what it is asked, what it tells while it works, and what drives it.

use std::path::PathBuf;

use agent_client_protocol_schema::v1::Cost;
use shared::types::{ImageFailureCause, ImageUpload, ToolOutput, WorkerCli, WorkerKind};
use tokio::sync::mpsc::UnboundedReceiver;

use super::pictures::PictureRef;

/// What a review looks at: the work not committed yet (untracked files included), a branch against a base, or one commit.
#[derive(Debug, Clone, PartialEq)]
pub enum WorkerScope {
    Uncommitted,
    Base(String),
    Commit(String),
}

/// One thing a worker did, in the shape the registry writes into its session's thread.
#[derive(Debug, Clone, PartialEq)]
pub enum WorkerEvent {
    Act {
        id: String,
        tool: String,
        detail: String,
    },
    /// `pictures`: where the pictures the call made are (an image generation), resolved by the run before it ends
    ActDone {
        id: String,
        ok: bool,
        output: Option<ToolOutput>,
        pictures: Vec<PictureRef>,
    },
    /// a picture an image run made, read and checked (pictures.rs): the registry keeps it and shows it
    Picture {
        picture: ImageUpload,
    },
    Say {
        text: String,
    },
    /// the run is over: `text` is its report
    End {
        ok: bool,
        text: String,
        error: Option<String>,
        cause: Option<ImageFailureCause>,
        files: Vec<String>,
        denied: u32,
        cost: Option<Cost>,
    },
}

#[derive(Debug, Clone)]
pub struct WorkerRunOptions {
    pub cwd: PathBuf,
    pub kind: WorkerKind,
    pub task: String,
    pub model: Option<String>,
    pub scope: WorkerScope,
}

/// A run under way: its events, and what stops it.
pub struct WorkerRun {
    pub events: UnboundedReceiver<WorkerEvent>,
    pub stop: Box<dyn Fn()>,
}

pub trait WorkerDriver {
    fn cli(&self) -> WorkerCli;
    fn run(&self, options: WorkerRunOptions) -> WorkerRun;
}
