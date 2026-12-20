use std::{io::BufRead, path::PathBuf};

use anyhow::Result;
use clap::{Parser, Subcommand};
use tokio::sync::watch;
use wavespeed_login::{run_job, Config, Job};

#[derive(Parser)]
#[command(name = "wavespeed-login", about = "Đăng nhập Google vào profile Chrome, rồi đăng nhập wavespeed.ai bằng Google")]
struct Cli {
    /// File cấu hình chứa tài khoản
    #[arg(short, long, default_value = "config.toml")]
    config: PathBuf,
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand, Clone, Copy)]
enum Cmd {
    /// (mặc định) Bước 1 + 2: đăng nhập Google rồi đăng nhập wavespeed
    Run,
    /// Chỉ bước 1: đăng nhập Google và lưu profile
    Google,
    /// Chỉ bước 2: đăng nhập wavespeed bằng Google trên profile đã lưu
    Wavespeed,
    /// Đăng nhập happywan.com bằng Google trên profile đã lưu
    Happywan,
    /// Đăng nhập happywan rồi bắt API tạo video (điền prompt, bấm tạo, log request)
    Capture,
    /// RECON HappyWan: login rồi ghi mọi API backend (không bấm tạo, không tốn credit)
    HappywanInspect,
    /// Đăng nhập fal.ai bằng Google trên profile đã lưu
    Fal,
    /// Đăng nhập fal, tạo 1 video và bắt API nội bộ (/api/agent-v2/chat)
    FalCapture,
    /// Gọi API nội bộ fal thẳng (không bấm UI), tạo video rồi tự tải về
    FalApi,
    /// Đăng nhập fal rồi trích & lưu cookie (để chạy không-Chrome sau này)
    FalCookies,
    /// Tạo video bằng HTTP thuần, KHÔNG mở Chrome (dùng cookie đã lưu)
    FalApiNoChrome,
    /// Soi DOM trang /agent (nút gửi, model) để debug — ghi vào logs/tool.log
    FalInspect,
    /// Mở Chrome bình thường (không tự động hoá) với profile đã lưu
    Open,
}

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let cfg = Config::read(&cli.config)?;
    let job = match cli.cmd.unwrap_or(Cmd::Run) {
        Cmd::Run => Job::Run,
        Cmd::Google => Job::Google,
        Cmd::Wavespeed => Job::Wavespeed,
        Cmd::Happywan => Job::Happywan,
        Cmd::Capture => Job::Capture,
        Cmd::HappywanInspect => Job::HappywanInspect,
        Cmd::Fal => Job::Fal,
        Cmd::FalCapture => Job::FalCapture,
        Cmd::FalApi => Job::FalApi,
        Cmd::FalCookies => Job::FalCookies,
        Cmd::FalApiNoChrome => Job::FalApiNoChrome,
        Cmd::FalInspect => Job::FalInspect,
        Cmd::Open => Job::Open,
    };

    let (tx, rx) = watch::channel(false);
    run_job(&cfg, job, rx, move || {
        // Chỉ bắt đầu đọc Enter khi trình duyệt được giữ mở.
        std::thread::spawn(move || {
            let mut line = String::new();
            let _ = std::io::stdin().lock().read_line(&mut line);
            let _ = tx.send(true);
        });
    })
    .await
}
