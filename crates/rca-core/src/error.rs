use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum RcaError {
    #[error("{0} not found: run scripts/setup-ffmpeg.ps1 (portable copy in tools/ffmpeg) or pass --ffmpeg-dir")]
    ToolNotFound(String),
    #[error("{program} failed (exit code {code:?}): {stderr}")]
    CommandFailed {
        program: String,
        code: Option<i32>,
        stderr: String,
    },
    #[error("unreadable ffprobe output: {0}")]
    Probe(String),
    #[error("file has no video stream")]
    NoVideoStream,
    #[error("no frame could be extracted")]
    NoFrames,
    #[error("cancelled")]
    Cancelled,
    #[error("{0}")]
    Invalid(String),
    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Image(#[from] image::ImageError),
}

pub type Result<T> = std::result::Result<T, RcaError>;

pub(crate) trait IoContext<T> {
    fn at(self, path: &Path) -> Result<T>;
}

impl<T> IoContext<T> for std::io::Result<T> {
    fn at(self, path: &Path) -> Result<T> {
        self.map_err(|source| RcaError::Io {
            path: path.to_path_buf(),
            source,
        })
    }
}
