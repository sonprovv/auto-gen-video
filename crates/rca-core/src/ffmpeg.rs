//! Locating and running FFmpeg / FFprobe. Arguments are always passed one by
//! one, never through a shell, so file names cannot inject commands.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use crate::error::{RcaError, Result};

#[derive(Clone, Debug)]
pub struct FfmpegTools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

impl FfmpegTools {
    /// Uses `dir` when given. Otherwise looks for a portable copy first, so
    /// nothing has to be installed system-wide: `RCA_FFMPEG_DIR`, then
    /// `tools/ffmpeg` next to the executable or in any parent of the current
    /// folder, and only then `PATH`.
    pub fn locate(dir: Option<&Path>) -> Result<Self> {
        let mut dirs: Vec<Option<PathBuf>> = Vec::new();
        match dir {
            Some(d) => dirs.push(Some(d.to_path_buf())),
            None => {
                if let Some(d) = std::env::var_os("RCA_FFMPEG_DIR") {
                    dirs.push(Some(PathBuf::from(d)));
                }
                let mut roots: Vec<PathBuf> = Vec::new();
                if let Some(exe_dir) = std::env::current_exe()
                    .ok()
                    .and_then(|p| p.parent().map(Path::to_path_buf))
                {
                    roots.extend(exe_dir.ancestors().map(Path::to_path_buf));
                }
                if let Ok(cwd) = std::env::current_dir() {
                    roots.extend(cwd.ancestors().map(Path::to_path_buf));
                }
                for root in roots {
                    let candidate = root.join("tools").join("ffmpeg");
                    if candidate.join(exe("ffmpeg")).is_file() {
                        dirs.push(Some(candidate));
                    }
                }
                dirs.push(None);
            }
        }
        for d in dirs {
            let (ffmpeg, ffprobe) = match &d {
                Some(d) => (d.join(exe("ffmpeg")), d.join(exe("ffprobe"))),
                None => (PathBuf::from(exe("ffmpeg")), PathBuf::from(exe("ffprobe"))),
            };
            if responds(&ffmpeg) && responds(&ffprobe) {
                return Ok(Self { ffmpeg, ffprobe });
            }
        }
        Err(RcaError::ToolNotFound("ffmpeg/ffprobe".into()))
    }

    pub fn ffmpeg_cmd(&self) -> Command {
        let mut c = command(&self.ffmpeg);
        c.arg("-hide_banner");
        c
    }

    pub fn ffprobe_cmd(&self) -> Command {
        command(&self.ffprobe)
    }
}

fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

fn responds(program: &Path) -> bool {
    command(program)
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub(crate) fn command(program: &Path) -> Command {
    let mut c = Command::new(program);
    c.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

/// Runs a command to completion and turns a non-zero exit into an error that
/// carries the end of stderr.
pub(crate) fn run(mut cmd: Command) -> Result<Output> {
    let program = Path::new(cmd.get_program())
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let out = cmd.output().map_err(|e| RcaError::CommandFailed {
        program: program.clone(),
        code: None,
        stderr: e.to_string(),
    })?;
    if !out.status.success() {
        return Err(RcaError::CommandFailed {
            program,
            code: out.status.code(),
            stderr: tail(&String::from_utf8_lossy(&out.stderr), 12),
        });
    }
    Ok(out)
}

fn tail(s: &str, n: usize) -> String {
    let lines: Vec<&str> = s.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}
