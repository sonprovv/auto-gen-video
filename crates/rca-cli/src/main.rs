use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;

use clap::{Parser, Subcommand, ValueEnum};
use rca_core::contact_sheet::SheetConfig;
use rca_core::ffmpeg::FfmpegTools;
use rca_core::metadata::probe;
use rca_core::preprocess::{collect_inputs, run_batch, PreprocessOptions, Progress, VideoStatus};
use rca_core::sampler::SamplingConfig;
use rca_core::Mode;

#[derive(Parser)]
#[command(
    name = "rca",
    version,
    about = "Rust Creative Analyzer: chuẩn bị gói phân tích video mẫu cho ChatGPT"
)]
struct Cli {
    /// Thư mục chứa ffmpeg.exe và ffprobe.exe (mặc định: tools/ffmpeg, rồi PATH)
    #[arg(long, global = true)]
    ffmpeg_dir: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// In metadata (JSON) của một video
    Probe { file: PathBuf },
    /// Tiền xử lý video/thư mục: metadata, phân cảnh, frame, contact sheet, prompt
    Preprocess {
        /// File video hoặc thư mục (quét đệ quy mp4/mov/mkv/webm/m4v)
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Thư mục project đầu ra
        #[arg(short, long, default_value = "output/project")]
        out: PathBuf,
        #[arg(long, value_enum, default_value_t = ModeArg::AppAds)]
        mode: ModeArg,
        /// Ngưỡng scene score của FFmpeg (0–1)
        #[arg(long, default_value_t = 0.30)]
        scene_threshold: f64,
        /// Số frame lấy mẫu đều mỗi giây
        #[arg(long, default_value_t = 1.0)]
        fps: f64,
        /// Số frame tối đa mỗi video
        #[arg(long, default_value_t = 48, value_parser = clap::value_parser!(u32).range(1..=500))]
        max_frames: u32,
        /// Số cột mỗi contact sheet
        #[arg(long, default_value_t = 3, value_parser = clap::value_parser!(u32).range(1..=6))]
        cols: u32,
        /// Số hàng mỗi contact sheet
        #[arg(long, default_value_t = 3, value_parser = clap::value_parser!(u32).range(1..=6))]
        rows: u32,
        /// Số video xử lý song song
        #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u32).range(1..=8))]
        workers: u32,
        /// Tách audio.mp3 để gửi kèm ChatGPT
        #[arg(long)]
        audio: bool,
        /// Bỏ qua cache, xử lý lại từ đầu
        #[arg(long)]
        force: bool,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum ModeArg {
    AppAds,
    Tiktok,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let tools = match FfmpegTools::locate(cli.ffmpeg_dir.as_deref()) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("Lỗi: {e}");
            return ExitCode::from(1);
        }
    };
    match cli.command {
        Command::Probe { file } => match probe(&tools, &file) {
            Ok(m) => {
                println!("{}", serde_json::to_string_pretty(&m).unwrap_or_default());
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("Lỗi: {e}");
                ExitCode::from(1)
            }
        },
        Command::Preprocess {
            inputs,
            out,
            mode,
            scene_threshold,
            fps,
            max_frames,
            cols,
            rows,
            workers,
            audio,
            force,
        } => {
            if !(scene_threshold > 0.0 && scene_threshold < 1.0) {
                eprintln!("Lỗi: --scene-threshold phải trong khoảng (0, 1)");
                return ExitCode::from(1);
            }
            if !(fps > 0.0 && fps <= 10.0) {
                eprintln!("Lỗi: --fps phải trong khoảng (0, 10]");
                return ExitCode::from(1);
            }
            let mut opts = PreprocessOptions::new(out);
            opts.mode = match mode {
                ModeArg::AppAds => Mode::AppAds,
                ModeArg::Tiktok => Mode::Tiktok,
            };
            opts.scene_threshold = scene_threshold;
            opts.sampling = SamplingConfig {
                fps,
                max_frames: max_frames as usize,
                ..Default::default()
            };
            opts.sheet = SheetConfig {
                cols,
                rows,
                ..Default::default()
            };
            opts.workers = workers as usize;
            opts.extract_audio = audio;
            opts.force = force;
            preprocess(&tools, &inputs, &opts)
        }
    }
}

fn preprocess(tools: &FfmpegTools, inputs: &[PathBuf], opts: &PreprocessOptions) -> ExitCode {
    let files = collect_inputs(inputs);
    if files.is_empty() {
        eprintln!("Lỗi: không tìm thấy video nào trong đầu vào");
        return ExitCode::from(1);
    }
    eprintln!("Xử lý {} file → {}", files.len(), opts.out_dir.display());
    let cancel = AtomicBool::new(false);
    let on_progress = |p: Progress| match p {
        Progress::Started { source, video_id } => {
            eprintln!("[{video_id}] bắt đầu: {}", source.display())
        }
        Progress::Stage { video_id, stage } => eprintln!("[{video_id}] {stage}"),
        Progress::Finished(_) => {}
    };
    let report = match run_batch(tools, &files, opts, &cancel, &on_progress) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("Lỗi: {e}");
            return ExitCode::from(1);
        }
    };

    println!();
    for v in &report.videos {
        let id = v.video_id.as_deref().unwrap_or("-");
        match v.status {
            VideoStatus::Processed | VideoStatus::Cached => {
                let tag = if v.status == VideoStatus::Cached {
                    "CACHE"
                } else {
                    "OK"
                };
                println!(
                    "{tag:<6} {id}  {:.1}s  {} cảnh, {} frame, {} sheet  ← {}",
                    v.duration_sec.unwrap_or(0.0),
                    v.scenes,
                    v.frames,
                    v.contact_sheets,
                    v.source
                );
                for w in &v.warnings {
                    println!("       cảnh báo: {w}");
                }
            }
            VideoStatus::Duplicate => println!(
                "TRÙNG  {id}  {} (giống {})",
                v.source,
                v.duplicate_of.as_deref().unwrap_or("?")
            ),
            VideoStatus::Failed => println!(
                "LỖI    {id}  {}: {}",
                v.source,
                v.error.as_deref().unwrap_or("?")
            ),
        }
    }
    println!(
        "\nTổng {}: {} xử lý, {} từ cache, {} trùng, {} lỗi",
        report.total, report.processed, report.cached, report.duplicates, report.failed
    );
    println!(
        "Báo cáo: {}",
        opts.out_dir.join("preprocess_report.json").display()
    );
    println!(
        "Gói phân tích: {}",
        opts.out_dir.join("references").display()
    );
    if report.failed > 0 {
        ExitCode::from(2)
    } else {
        ExitCode::SUCCESS
    }
}
