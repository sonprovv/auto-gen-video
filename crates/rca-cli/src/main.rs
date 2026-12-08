use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;

use clap::{Parser, Subcommand, ValueEnum};
use rca_core::check::{CheckReport, CheckStatus};
use rca_core::contact_sheet::SheetConfig;
use rca_core::dna::build_dna_prompt;
use rca_core::ffmpeg::FfmpegTools;
use rca_core::metadata::probe;
use rca_core::preprocess::{collect_inputs, run_batch, PreprocessOptions, Progress, VideoStatus};
use rca_core::project::check_project;
use rca_core::sampler::SamplingConfig;
use rca_core::Mode;
use rca_core::{
    assets::scan_assets, briefs::build_briefs_prompt, briefs::BriefsOptions, export::export,
};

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
    /// Kiểm tra analysis.json của từng video và creative_dna.json; tạo prompt sửa lỗi
    Check {
        /// Thư mục project (đầu ra của preprocess)
        project: PathBuf,
    },
    /// Tạo dna_prompt.md (Template B) từ các analysis.json hợp lệ
    Dna {
        /// Thư mục project
        project: PathBuf,
        /// File JSON App Profile hoặc TikTok Profile
        #[arg(long)]
        profile: Option<PathBuf>,
        /// Số concept cần đề xuất (mặc định: 3 app_ads, 4 tiktok)
        #[arg(long, value_parser = clap::value_parser!(u32).range(1..=20))]
        concepts: Option<u32>,
    },
    /// Quét thư mục asset thật (logo, screenshot, quay màn hình) vào assets/manifest.json
    Assets {
        /// Thư mục project
        project: PathBuf,
        /// Thư mục chứa asset
        dir: PathBuf,
    },
    /// Tạo briefs_prompt.md (Template C) từ creative_dna.json + profile + asset
    Briefs {
        /// Thư mục project
        project: PathBuf,
        /// File JSON App Profile hoặc TikTok Profile
        #[arg(long)]
        profile: PathBuf,
        /// Thời lượng mỗi video, giây (mặc định: 15 app_ads, 30 tiktok)
        #[arg(long)]
        duration: Option<f64>,
        /// Tỷ lệ, cách nhau bởi dấu phẩy (mặc định: 9:16,16:9,1:1 app_ads; 9:16 tiktok)
        #[arg(long, value_delimiter = ',')]
        ratios: Option<Vec<String>>,
        /// Ngôn ngữ chữ/voice (mặc định: theo profile)
        #[arg(long)]
        language: Option<String>,
        /// Chỉ viết brief cho các concept này (mặc định: tất cả)
        #[arg(long, value_delimiter = ',')]
        concepts: Option<Vec<String>>,
        /// Brief kể chuyện: tình huống, cảnh AI và nhân vật hư cấu quanh footage thật
        #[arg(long)]
        ai_story: bool,
        /// Không voiceover: chỉ chữ trên màn hình và nhạc
        #[arg(long)]
        no_voiceover: bool,
    },
    /// Xuất gói Muse: muse_input.json, prompts.csv/txt, brief.md từng creative
    Export {
        /// Thư mục project
        project: PathBuf,
        /// Chép các asset được dùng vào export/assets
        #[arg(long)]
        copy_assets: bool,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum ModeArg {
    /// Also accepts `app_ads`, the spelling used in the JSON files.
    #[value(alias = "app_ads")]
    AppAds,
    Tiktok,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    // Checking and prompt building need no FFmpeg.
    match &cli.command {
        Command::Check { project } => return check(project),
        Command::Dna {
            project,
            profile,
            concepts,
        } => return dna(project, profile.as_deref(), *concepts),
        Command::Assets { project, dir } => return assets(project, dir),
        Command::Briefs {
            project,
            profile,
            duration,
            ratios,
            language,
            concepts,
            ai_story,
            no_voiceover,
        } => {
            let opts = BriefsOptions {
                profile: profile.clone(),
                duration_sec: *duration,
                ratios: ratios.clone(),
                language: language.clone(),
                concept_ids: concepts.clone(),
                ai_story: *ai_story,
                no_voiceover: *no_voiceover,
            };
            return briefs(project, &opts);
        }
        Command::Export {
            project,
            copy_assets,
        } => return export_cmd(project, *copy_assets),
        _ => {}
    }
    let tools = match FfmpegTools::locate(cli.ffmpeg_dir.as_deref()) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("Lỗi: {e}");
            return ExitCode::from(1);
        }
    };
    match cli.command {
        Command::Check { .. }
        | Command::Dna { .. }
        | Command::Assets { .. }
        | Command::Briefs { .. }
        | Command::Export { .. } => unreachable!("handled above"),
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

fn status_tag(s: CheckStatus) -> &'static str {
    match s {
        CheckStatus::Missing => "CHƯA CÓ",
        CheckStatus::Valid => "OK",
        CheckStatus::ValidWithWarnings => "OK*",
        CheckStatus::Invalid => "LỖI",
    }
}

fn print_report(r: &CheckReport, dir: &Path) {
    let note = if r.normalized {
        "  (đã chuẩn hoá thành .json, bản gốc lưu .raw.txt)"
    } else {
        ""
    };
    println!(
        "{:<8} {}  {}{note}",
        status_tag(r.status),
        r.subject,
        r.document
    );
    for e in &r.errors {
        println!("         lỗi: {e}");
    }
    for w in &r.warnings {
        println!("         cảnh báo: {w}");
    }
    if let Some(fix) = &r.fix_prompt {
        println!("         → gửi lại ChatGPT: {}", dir.join(fix).display());
    }
}

fn check(project: &Path) -> ExitCode {
    let result = match check_project(project) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("Lỗi: {e}");
            return ExitCode::from(1);
        }
    };
    let refs = project.join("references");
    for r in &result.analyses {
        print_report(r, &refs.join(&r.subject));
    }
    print_report(&result.dna, project);
    print_report(&result.briefs, project);
    let usable = result
        .analyses
        .iter()
        .filter(|r| r.status.is_usable())
        .count();
    let missing = result
        .analyses
        .iter()
        .filter(|r| r.status == CheckStatus::Missing)
        .count();
    let invalid = result
        .analyses
        .iter()
        .filter(|r| r.status == CheckStatus::Invalid)
        .count();
    println!(
        "\nPhân tích: {usable}/{} hợp lệ, {missing} chưa có, {invalid} lỗi. Báo cáo: {}",
        result.analyses.len(),
        project.join("check_report.json").display()
    );
    if missing > 0 {
        println!("Lưu JSON ChatGPT trả về thành analysis.json (hoặc analysis.txt) trong thư mục ref_… tương ứng.");
    }
    if result.has_errors() {
        ExitCode::from(2)
    } else {
        ExitCode::SUCCESS
    }
}

fn dna(project: &Path, profile: Option<&Path>, concepts: Option<u32>) -> ExitCode {
    match build_dna_prompt(project, profile, concepts.map(|c| c as usize)) {
        Ok(p) => {
            println!(
                "Đã tạo {} từ {} video: {}",
                project.join(&p.prompt_file).display(),
                p.request.reference_ids.len(),
                p.request.reference_ids.join(", ")
            );
            println!("Số concept yêu cầu: {}", p.request.concept_count);
            if p.request.profile.is_none() {
                println!("Chưa có profile: concept sẽ chỉ dựa trên pattern. Thêm --profile để bám sát app/kênh.");
            }
            for (id, status) in &p.excluded {
                println!("Bỏ qua {id}: {}", status_tag(*status));
            }
            println!(
                "Dán prompt vào ChatGPT, lưu JSON trả về thành {} rồi chạy `rca check`.",
                project.join("creative_dna.json").display()
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("Lỗi: {e}");
            ExitCode::from(1)
        }
    }
}

fn assets(project: &Path, dir: &Path) -> ExitCode {
    match scan_assets(project, dir) {
        Ok(m) => {
            for a in &m.assets {
                let kind = serde_json::to_value(a.kind)
                    .ok()
                    .and_then(|v| v.as_str().map(String::from))
                    .unwrap_or_default();
                let desc = if a.description.is_empty() {
                    "(chưa có mô tả)"
                } else {
                    a.description.as_str()
                };
                println!("{:<24} {:<17} {}  ← {}", a.asset_id, kind, desc, a.file);
            }
            println!(
                "\n{} asset trong {}. Sửa \"kind\"/\"description\" trong file này nếu cần: ChatGPT chỉ biết asset qua mô tả.",
                m.assets.len(),
                rca_core::assets::manifest_path(project).display()
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("Lỗi: {e}");
            ExitCode::from(1)
        }
    }
}

fn briefs(project: &Path, opts: &BriefsOptions) -> ExitCode {
    match build_briefs_prompt(project, opts) {
        Ok(p) => {
            let r = &p.request;
            println!("Đã tạo {}", project.join(&p.prompt_file).display());
            println!(
                "{} concept ({}) × {} tỷ lệ ({}) = {} video, {}s, ngôn ngữ {}",
                r.concept_ids.len(),
                r.concept_ids.join(", "),
                r.ratios.len(),
                r.ratios.join(", "),
                r.concept_ids.len() * r.ratios.len(),
                r.duration_sec,
                r.language
            );
            for w in &p.warnings {
                println!("cảnh báo: {w}");
            }
            println!(
                "Dán prompt vào ChatGPT, lưu JSON trả về thành {} rồi chạy `rca check`, sau đó `rca export`.",
                project.join("briefs.json").display()
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("Lỗi: {e}");
            ExitCode::from(1)
        }
    }
}

fn export_cmd(project: &Path, copy_assets: bool) -> ExitCode {
    match export(project, copy_assets) {
        Ok(s) => {
            println!(
                "Đã xuất {} creative vào {}: {} ready, {} needs_assets, {} needs_review",
                s.creatives, s.dir, s.ready, s.needs_assets, s.needs_review
            );
            if copy_assets {
                println!("Đã chép {} asset.", s.copied_assets);
            }
            for w in &s.warnings {
                println!("cảnh báo: {w}");
            }
            println!("Mở creatives/<id>/brief.md để duyệt, copy prompt.txt sang Muse. Tool không tự gửi đơn.");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("Lỗi: {e}");
            ExitCode::from(1)
        }
    }
}
