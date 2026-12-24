//! Logic dùng chung cho CLI (`wavespeed-login`) và giao diện (`wavespeed-gui`).

use std::{
    net::TcpListener,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Mutex,
    time::{Duration, Instant},
};

use anyhow::{anyhow, bail, Context, Result};
use chromiumoxide::{
    browser::Browser,
    cdp::browser_protocol::{
        input::{DispatchKeyEventParams, DispatchKeyEventType, InsertTextParams},
        page::AddScriptToEvaluateOnNewDocumentParams,
    },
    error::CdpError,
    layout::Point,
    page::ScreenshotParams,
    Page,
};
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::{process::Child, sync::watch, time::sleep};

pub const WAVESPEED_URL: &str = "https://wavespeed.ai/vi/video-generator";
const HAPPYWAN_URL: &str = "https://www.happywan.com/";
const FAL_URL: &str = "https://fal.ai/dashboard";
const WAVESPEED_SIGNIN: &str = "https://wavespeed.ai/vi/sign-in?redirect=%2Fvi%2Fvideo-generator";
const GOOGLE_SIGNIN: &str =
    "https://accounts.google.com/ServiceLogin?hl=vi&continue=https%3A%2F%2Fmyaccount.google.com%2F";
const GOOGLE_MYACCOUNT: &str = "https://myaccount.google.com/";
const WS_GOOGLE_BTN: &str = r#"button[aria-label="Sign in with Google"]"#;
// Trang đăng nhập v3 của Google dùng input[name="identifier"] type="text".
const G_EMAIL: &str = r#"input[name="identifier"], input[type="email"]"#;
const G_PASSWORD: &str =
    r#"input[name="Passwd"], input[type="password"]:not([name="hiddenPassword"]):not([aria-hidden="true"])"#;
const PLACEHOLDER_EMAIL: &str = "ban@gmail.com";

// ---------------------------------------------------------------- log

static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());
static LOG_FILE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Đường dẫn file log (logs/tool.log cạnh thư mục chạy). Tạo thư mục nếu chưa có.
pub fn log_file_path() -> PathBuf {
    LOG_FILE
        .get_or_init(|| {
            let dir = std::env::current_dir().unwrap_or_default().join("logs");
            let _ = std::fs::create_dir_all(&dir);
            dir.join("tool.log")
        })
        .clone()
}

/// Giờ phút giây theo giờ VN (UTC+7), không cần crate ngoài.
fn now_hms() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
        + 7 * 3600;
    let d = secs % 86400;
    format!("{:02}:{:02}:{:02}", d / 3600, (d % 3600) / 60, d % 60)
}

/// Ngày hiện tại (UTC+7) dạng YYYYMMDD — dùng cho placeholder {date} trong tên file.
fn now_date() -> String {
    let days = (std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
        + 7 * 3600)
        / 86400;
    // Thuật toán civil_from_days (Howard Hinnant).
    let z = days as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{:04}{:02}{:02}", y, m, d)
}

/// Làm sạch một mảnh tên file (giống safe_name của migoo): thường hoá, chỉ giữ [a-z0-9._@-],
/// ký tự khác gộp thành '_', tối đa 90 ký tự.
fn sanitize_part(s: &str) -> String {
    let mut out = String::new();
    let mut prev_us = false;
    for c in s.trim().to_lowercase().chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '@' | '-') {
            out.push(c);
            prev_us = false;
        } else if !prev_us {
            out.push('_');
            prev_us = true;
        }
    }
    out.chars().take(90).collect()
}

/// Dựng đường dẫn file video tải về theo config (giống migoo: mặc định `<email>_video.mp4`,
/// trùng thì thêm `_2`, `_3`…). Hỗ trợ placeholder: {email} {model} {chat} {date} {prompt}.
pub fn video_out_path(cfg: &Config, chat_id: &str) -> std::path::PathBuf {
    let dir_name = cfg
        .video_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(FAL_DEFAULT_VIDEO_DIR);
    let dir = std::env::current_dir().unwrap_or_default().join(dir_name);
    let _ = std::fs::create_dir_all(&dir);

    let tmpl = cfg
        .video_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(FAL_DEFAULT_NAME_TEMPLATE);
    let email = if cfg.email.trim().is_empty() {
        "acc".to_string()
    } else {
        sanitize_part(&cfg.email)
    };
    let model = cfg.fal_model.as_deref().unwrap_or(FAL_DEFAULT_MODEL);
    let prompt_head: String = cfg
        .fal_prompt
        .as_deref()
        .unwrap_or("")
        .chars()
        .take(30)
        .collect();

    let mut name = tmpl
        .replace("{email}", &email)
        .replace("{model}", &sanitize_part(model))
        .replace("{chat}", chat_id)
        .replace("{chatid}", chat_id)
        .replace("{date}", &now_date())
        .replace("{prompt}", &sanitize_part(&prompt_head));
    // Bỏ đuôi .mp4 nếu người dùng tự gõ, và thay ký tự cấm trên Windows.
    name = name.trim().trim_end_matches(".mp4").trim().to_string();
    name = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            _ => c,
        })
        .collect();
    if name.is_empty() {
        name = format!("fal_{chat_id}");
    }

    let mut candidate = dir.join(format!("{name}.mp4"));
    let mut n = 2;
    while candidate.exists() {
        candidate = dir.join(format!("{name}_{n}.mp4"));
        n += 1;
    }
    candidate
}

/// In ra console, ghi vào file log, và lưu lại cho giao diện đọc.
pub fn log_line(line: String) {
    println!("{line}");
    let stamped = format!("[{}] {line}", now_hms());
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_file_path())
    {
        use std::io::Write;
        let _ = writeln!(f, "{stamped}");
    }
    LOG.lock().unwrap().push(line);
}

/// Lấy (và xoá) các dòng log mới từ lần gọi trước.
pub fn take_logs() -> Vec<String> {
    std::mem::take(&mut *LOG.lock().unwrap())
}

/// Ghi full (không cắt) một bản ghi API ra `logs/happywan_capture_full.txt` để phân tích
/// cấu trúc endpoint tạo/poll task mà không bị log cắt ngắn.
fn append_capture(kind: &str, url: &str, body: &str) {
    let path = log_file_path()
        .parent()
        .map(|d| d.join("happywan_capture_full.txt"))
        .unwrap_or_else(|| PathBuf::from("logs/happywan_capture_full.txt"));
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        use std::io::Write;
        let _ = writeln!(f, "===== {} [{}] {} =====\n{}\n", kind, now_hms(), url, body);
    }
}

macro_rules! say {
    ($($t:tt)*) => { $crate::log_line(format!($($t)*)) };
}

// ---------------------------------------------------------------- config

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Job {
    /// Bước 1 + 2
    Run,
    /// Chỉ đăng nhập Google, lưu profile
    Google,
    /// Chỉ đăng nhập wavespeed bằng profile đã lưu
    Wavespeed,
    /// Chỉ đăng nhập happywan bằng profile đã lưu
    Happywan,
    /// Đăng nhập happywan rồi bắt API tạo video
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
    /// Soi DOM trang /agent (nút gửi, model...) để debug — ghi vào log
    FalInspect,
    /// Mở Chrome thường với profile đã lưu
    Open,
}

/// Một prompt kèm số video muốn tạo (mặc định 2).
#[derive(Clone, Serialize, Deserialize)]
pub struct PromptSpec {
    pub text: String,
    #[serde(default = "default_count")]
    pub count: u32,
}

fn default_count() -> u32 {
    2
}

impl Default for PromptSpec {
    fn default() -> Self {
        Self {
            text: String::new(),
            count: default_count(),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub password: String,
    #[serde(default = "default_profile_dir")]
    pub profile_dir: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chrome_path: Option<PathBuf>,
    #[serde(default = "default_timeout")]
    pub manual_timeout_secs: u64,
    /// Prompt tạo video fal (để trống = dùng mặc định). Nêu rõ là VIDEO để Agent chọn model free.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fal_prompt: Option<String>,
    /// Model fal muốn chọn trong dropdown (mặc định "H3 Max Text to Video").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fal_model: Option<String>,
    /// Thư mục lưu video tải về (mặc định "videos").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_dir: Option<String>,
    /// Mẫu tên file video. Placeholder: {email} {model} {chat} {date} {prompt}.
    /// Mặc định "{email}_video" (giống migoo). Trùng tên tự thêm _2, _3…
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_name: Option<String>,
    /// Danh sách tài khoản chạy hàng loạt, mỗi dòng dạng "email|password".
    #[serde(default)]
    pub accounts: Vec<String>,
    /// Danh sách prompt + số video cho chế độ chạy hàng loạt.
    #[serde(default)]
    pub prompts: Vec<PromptSpec>,
    /// Nhà cung cấp mua mail API ("gmailvip" hoặc "1trieumail").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mail_provider: Option<String>,
    /// API Key của gmailvip.vn / 1trieumail.com.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mail_api_key: Option<String>,
    /// ID gói mail được chọn gần nhất.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mail_product_id: Option<String>,
    /// Thư mục chứa file config: đường dẫn tương đối được tính từ đây.
    #[serde(skip)]
    pub base_dir: PathBuf,
}

/// Prompt mặc định khi config không đặt `fal_prompt`.
pub const FAL_DEFAULT_PROMPT: &str =
    "Create a 5-second video: a cute orange cat playing with a ball of yarn in a cozy room, cinematic, slow motion";

/// Model mặc định (nhãn đúng như trong dropdown fal) khi config không đặt `fal_model`.
pub const FAL_DEFAULT_MODEL: &str = "H3 Max Text to Video";

/// Thư mục lưu video mặc định khi config không đặt `video_dir`.
pub const FAL_DEFAULT_VIDEO_DIR: &str = "videos";

/// Mẫu tên file video mặc định (giống migoo: `<email>_video.mp4`).
pub const FAL_DEFAULT_NAME_TEMPLATE: &str = "{email}_video";

fn default_profile_dir() -> PathBuf {
    PathBuf::from("profiles/default")
}
fn default_timeout() -> u64 {
    300
}

impl Default for Config {
    fn default() -> Self {
        Self {
            email: String::new(),
            password: String::new(),
            profile_dir: default_profile_dir(),
            chrome_path: None,
            manual_timeout_secs: default_timeout(),
            fal_prompt: None,
            fal_model: None,
            video_dir: None,
            video_name: None,
            accounts: Vec::new(),
            prompts: Vec::new(),
            mail_provider: None,
            mail_api_key: None,
            mail_product_id: None,
            base_dir: std::env::current_dir().unwrap_or_default(),
        }
    }
}

fn base_dir_of(path: &Path) -> PathBuf {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_default().join(path)
    };
    abs.parent().map(Path::to_path_buf).unwrap_or_default()
}

impl Config {
    /// Đọc config; file chưa có thì trả về mặc định.
    pub fn read(path: &Path) -> Result<Self> {
        let mut cfg = if path.exists() {
            let raw = std::fs::read_to_string(path)
                .with_context(|| format!("Không đọc được {}", path.display()))?;
            toml::from_str::<Config>(&raw).context("File cấu hình sai định dạng TOML")?
        } else {
            Config::default()
        };
        cfg.base_dir = base_dir_of(path);
        Ok(cfg)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let body = toml::to_string_pretty(self)?;
        let text = format!("# Tạo bởi wavespeed-login.\n{body}");
        std::fs::write(path, text).with_context(|| format!("Không ghi được {}", path.display()))
    }

    pub fn validate(&self) -> Result<()> {
        let e = self.email.trim();
        if e.is_empty() || e == PLACEHOLDER_EMAIL || !e.contains('@') {
            bail!("Hãy nhập email Google hợp lệ");
        }
        Ok(())
    }

    /// Tạo một Config riêng cho 1 tài khoản (email|password) trong lô chạy hàng loạt.
    /// Mỗi tài khoản có profile Chrome riêng, đặt tên theo email dưới `profiles/`.
    pub fn for_account(&self, email: &str, password: &str) -> Config {
        let safe: String = email
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        // Đặt cạnh profile_dir hiện tại (mặc định: profiles/<email>).
        let parent = self
            .profile_dir
            .parent()
            .map(Path::to_path_buf)
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| PathBuf::from("profiles"));
        let mut c = self.clone();
        c.email = email.to_string();
        c.password = password.to_string();
        c.profile_dir = parent.join(safe);
        c
    }

    pub fn profile_path(&self) -> Result<PathBuf> {
        let p = self.profile_dir_abs();
        std::fs::create_dir_all(&p)?;
        Ok(p)
    }

    /// Đường dẫn profile tuyệt đối, KHÔNG tạo thư mục (để kiểm tra trạng thái).
    pub fn profile_dir_abs(&self) -> PathBuf {
        if self.profile_dir.is_absolute() {
            self.profile_dir.clone()
        } else {
            self.base_dir.join(&self.profile_dir)
        }
    }

    pub fn chrome(&self) -> Option<PathBuf> {
        if let Some(p) = &self.chrome_path {
            return Some(p.clone());
        }
        let mut candidates = vec![
            PathBuf::from(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
            PathBuf::from(r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe"),
        ];
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            candidates.push(PathBuf::from(local).join(r"Google\Chrome\Application\chrome.exe"));
        }
        candidates.into_iter().find(|p| p.exists())
    }

}

// ---------------------------------------------------------------- browser

struct Session {
    browser: Browser,
    handler: tokio::task::JoinHandle<()>,
    child: Child,
}

fn free_port() -> Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    Ok(listener.local_addr()?.port())
}

/// Khởi chạy Chrome THẬT giống tool migoo: tự spawn chrome.exe với cổng debug,
/// KHÔNG có cờ tự động hoá của thư viện (`--enable-automation`...), rồi nối vào qua CDP.
/// Nhờ vậy `navigator.webdriver` vẫn là false và Google ít chặn hơn.
async fn launch_cdp(cfg: &Config) -> Result<Session> {
    let chrome = cfg
        .chrome()
        .context("Không tìm thấy chrome.exe, hãy đặt chrome_path trong config")?;
    let profile = cfg.profile_path()?;
    say!("Profile: {}", profile.display());

    let port = free_port()?;
    let mut child = tokio::process::Command::new(&chrome)
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg(format!("--remote-debugging-port={port}"))
        .arg("--no-first-run")
        .arg("--no-default-browser-check")
        .arg("--new-window")
        .arg("--disable-background-timer-throttling")
        .arg("--disable-backgrounding-occluded-windows")
        .arg("--disable-renderer-backgrounding")
        .arg("--disable-features=CalculateNativeWinOcclusion")
        .arg("--lang=vi-VN")
        .arg("--window-size=1280,900")
        .arg("about:blank")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("Không mở được Chrome (profile này có đang mở ở cửa sổ Chrome khác không?)")?;

    // Chờ cổng DevTools sẵn sàng rồi nối vào.
    let url = format!("http://127.0.0.1:{port}");
    let deadline = Instant::now() + Duration::from_secs(20);
    let connected = loop {
        if let Ok(Some(status)) = child.try_wait() {
            bail!("Chrome thoát ngay (mã {status:?}) — profile có thể đang mở ở cửa sổ khác");
        }
        match Browser::connect(url.clone()).await {
            Ok(pair) => break pair,
            Err(_) if Instant::now() < deadline => sleep(Duration::from_millis(300)).await,
            Err(e) => {
                let _ = child.kill().await;
                return Err(e).context("Không nối được tới Chrome qua DevTools");
            }
        }
    };
    let (browser, mut handler) = connected;
    let handler = tokio::spawn(async move {
        while let Some(event) = handler.next().await {
            if let Err(CdpError::Ws(_)) = event {
                break;
            }
        }
    });
    Ok(Session { browser, handler, child })
}

impl Session {
    async fn close(mut self) {
        let _ = self.browser.close().await;
        let _ = self.child.kill().await;
        let _ = self.child.wait().await;
        let _ = self.handler.await;
    }
}

/// Tạo tab mới đã bật che dấu vết tự động hoá (webdriver, plugins, webgl, languages) rồi mở url.
async fn stealth_page(browser: &Browser, url: &str) -> Result<Page> {
    let page = browser.new_page("about:blank").await?;
    // KHÔNG dùng enable_stealth_mode: nó vá đè WebGL getParameter để giả GPU,
    // làm hỏng SDK chống bot (vd Alibaba của happywan) -> "getParameter is not a function"
    // -> backend từ chối đăng nhập. Ở đây ta nối vào Chrome thật (không cờ automation)
    // nên navigator.webdriver vốn đã là undefined; chỉ che thêm cho chắc, KHÔNG đụng WebGL.
    let _ = page
        .evaluate_on_new_document(AddScriptToEvaluateOnNewDocumentParams::new(
            "try{Object.defineProperty(navigator,'webdriver',{get:()=>undefined});}catch(e){}\
             try{Object.defineProperty(navigator,'languages',{get:()=>['vi-VN','vi','en-US']});}catch(e){}"
                .to_string(),
        ))
        .await;
    page.goto(url).await?;
    Ok(page)
}

async fn url_of(page: &Page) -> String {
    page.url().await.ok().flatten().unwrap_or_default()
}

async fn js_bool(page: &Page, js: String) -> bool {
    match page.evaluate(js).await {
        Ok(v) => v.into_value::<bool>().unwrap_or(false),
        Err(_) => false,
    }
}

/// Chạy một biểu thức JS (có thể async/Promise) và trả giá trị JSON.
async fn eval_json(page: &Page, script: String) -> Result<serde_json::Value> {
    use chromiumoxide::cdp::js_protocol::runtime::EvaluateParams;
    let params = EvaluateParams::builder()
        .expression(script)
        .await_promise(true)
        .return_by_value(true)
        .build()
        .map_err(|e| anyhow!(e))?;
    let res = page.execute(params).await?;
    Ok(res.result.result.value.clone().unwrap_or(serde_json::Value::Null))
}

/// Giải mã base64 (chuẩn, có '+' '/' '='), bỏ qua ký tự lạ.
fn b64_decode(s: &str) -> Vec<u8> {
    fn val(c: u8) -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for &c in s.as_bytes() {
        if let Some(v) = val(c) {
            buf = (buf << 6) | v as u32;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((buf >> bits) as u8);
            }
        }
    }
    out
}

/// Sinh một id 20 ký tự dạng XID (bảng base32hex 0-9a-v) đủ ngẫu nhiên cho chatId/turnId.
fn rand_xid() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    static CTR: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut x = nanos
        ^ (std::process::id() as u64).wrapping_mul(0x9E3779B97F4A7C15)
        ^ CTR.fetch_add(1, Ordering::Relaxed).wrapping_mul(0x2545F4914F6CDD1D);
    if x == 0 {
        x = 0x1234_5678_9abc_def0;
    }
    const A: &[u8; 32] = b"0123456789abcdefghijklmnopqrstuv";
    let mut s = String::with_capacity(20);
    for _ in 0..20 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        s.push(A[(x % 32) as usize] as char);
    }
    s
}

/// Tìm URL .mp4 đầu tiên trong một đoạn text (không dùng regex crate).
fn find_mp4(t: &str) -> Option<String> {
    let i = t.find(".mp4")?;
    let start = t[..i].rfind("https")?;
    let url = &t[start..i + 4];
    if url.contains('"') || url.contains('\\') || url.contains(' ') {
        return None;
    }
    Some(url.to_string())
}

/// Đọc giá trị chuỗi của một field JSON dạng `"key":"<value>"` (bỏ qua biến thể `"key":null`).
/// Trả về occurrence đầu tiên có giá trị chuỗi.
fn json_string_field(body: &str, key: &str) -> Option<String> {
    let pat = format!("\"{key}\":\"");
    let idx = body.find(&pat)? + pat.len();
    let rest = &body[idx..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

/// Từ body JSON của HappyWan (gw.happyhorse.com/api/task/{id} hoặc workspaces), nếu task đã
/// SUCCEEDED thì trả về URL mp4 tốt nhất. Ưu tiên bản transcode bền (720p_h264 `?v=2`,
/// rồi 480p_h264), nếu chưa có thì dùng `resultVideoUrl` (link ký, hết hạn nhanh).
/// Trả về (url, is_durable).
fn find_hw_mp4(body: &str) -> Option<(String, bool)> {
    if !body.contains("SUCCEEDED") {
        return None;
    }
    for key in ["720p_h264", "480p_h264"] {
        if let Some(u) = json_string_field(body, key) {
            if u.contains(".mp4") {
                return Some((u, true));
            }
        }
    }
    if let Some(u) = json_string_field(body, "resultVideoUrl") {
        if u.contains(".mp4") {
            return Some((u, false));
        }
    }
    None
}

/// Trích cookie fal.ai (gồm cả httpOnly) từ trình duyệt để dùng cho chế độ không-Chrome.
async fn harvest_fal_cookies(page: &Page) -> Result<String> {
    use chromiumoxide::cdp::browser_protocol::network::GetCookiesParams;
    let res = page.execute(GetCookiesParams::default()).await?;
    let mut parts = Vec::new();
    for c in &res.result.cookies {
        if c.domain.trim_start_matches('.').ends_with("fal.ai") {
            parts.push(format!("{}={}", c.name, c.value));
        }
    }
    Ok(parts.join("; "))
}

/// Phần tử tồn tại, đang hiển thị và không bị disabled.
async fn visible(page: &Page, selector: &str) -> bool {
    let sel = serde_json::to_string(selector).unwrap();
    js_bool(
        page,
        format!(
            "(() => {{ const e = document.querySelector({sel}); if (!e) return false; \
             const r = e.getBoundingClientRect(); const s = getComputedStyle(e); \
             return r.width > 0 && r.height > 0 && s.visibility !== 'hidden' \
                    && s.display !== 'none' && !e.disabled; }})()"
        ),
    )
    .await
}

async fn wait_visible(page: &Page, selector: &str, timeout: Duration) -> Result<()> {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if visible(page, selector).await {
            return Ok(());
        }
        sleep(Duration::from_millis(500)).await;
    }
    bail!("Hết thời gian chờ phần tử {selector}")
}

/// Toạ độ tâm phần tử (sau khi cuộn tới). Không dùng DOM node id của chromiumoxide
/// vì id có thể cũ sau khi trang chuyển hướng ("Could not find node with given id").
async fn center_of(page: &Page, selector: &str) -> Option<Point> {
    let sel = serde_json::to_string(selector).unwrap();
    let js = format!(
        "(() => {{ const e = document.querySelector({sel}); if (!e) return null; \
         e.scrollIntoView({{block: 'center', inline: 'center'}}); \
         const r = e.getBoundingClientRect(); \
         return [r.left + r.width / 2, r.top + r.height / 2]; }})()"
    );
    let v = page.evaluate_expression(js).await.ok()?;
    let [x, y] = v.into_value::<Option<[f64; 2]>>().ok()??;
    Some(Point { x, y })
}

/// Click chuột thật (CDP Input) vào tâm phần tử.
async fn click(page: &Page, selector: &str) -> Result<()> {
    let p = center_of(page, selector)
        .await
        .with_context(|| format!("Không tìm thấy phần tử {selector}"))?;
    page.click(p).await?;
    Ok(())
}

async fn press_enter(page: &Page) -> Result<()> {
    for kind in [DispatchKeyEventType::KeyDown, DispatchKeyEventType::KeyUp] {
        let is_down = kind == DispatchKeyEventType::KeyDown;
        let mut b = DispatchKeyEventParams::builder()
            .r#type(kind)
            .key("Enter")
            .code("Enter")
            .windows_virtual_key_code(13)
            .native_virtual_key_code(13);
        if is_down {
            b = b.text("\r");
        }
        page.execute(b.build().map_err(|e| anyhow!(e))?).await?;
    }
    Ok(())
}

/// Click vào ô, bôi đen nội dung cũ, chèn text (mọi ký tự Unicode) rồi nhấn Enter.
async fn fill_and_submit(page: &Page, selector: &str, text: &str) -> Result<()> {
    click(page, selector).await?;
    let sel = serde_json::to_string(selector).unwrap();
    js_bool(
        page,
        format!("(() => {{ const e = document.querySelector({sel}); e.focus(); e.select(); return true; }})()"),
    )
    .await;
    page.execute(InsertTextParams::new(text)).await?;
    sleep(Duration::from_millis(500)).await;
    // Ưu tiên bấm nút "Tiếp theo/Next" của Google (Enter hay không submit được);
    // không thấy nút thì mới dùng Enter.
    let clicked_next = js_bool(
        page,
        r#"(() => {
            for (const id of ['#identifierNext', '#passwordNext']) {
                const n = document.querySelector(id);
                if (n && n.offsetParent) { (n.querySelector('button') || n).click(); return true; }
            }
            const btns = [...document.querySelectorAll('button')].filter(b => b.offsetParent);
            const nx = btns.find(b => /^(next|tiếp theo|tiếp|continue|đăng nhập)$/i.test((b.innerText || '').trim()));
            if (nx) { nx.click(); return true; }
            return false;
        })()"#
            .to_string(),
    )
    .await;
    if !clicked_next {
        press_enter(page).await?;
    }
    Ok(())
}

/// Lấy innerText của trang (chữ thường, để dò thông báo của Google).
async fn page_text(page: &Page) -> String {
    page.evaluate_expression("(document.body && document.body.innerText || '').toLowerCase()")
        .await
        .ok()
        .and_then(|v| v.into_value::<String>().ok())
        .unwrap_or_default()
}

/// Click phần tử (button/a/[role=button]) có innerText chứa `text` (không phân biệt hoa thường).
async fn click_by_text(page: &Page, text: &str) -> bool {
    let needle = serde_json::to_string(&text.to_lowercase()).unwrap();
    js_bool(
        page,
        format!(
            r#"(() => {{
                const t = {needle};
                const el = [...document.querySelectorAll('button, a, [role="button"]')]
                    .find(e => e.offsetParent !== null && (e.innerText || '').toLowerCase().includes(t));
                if (el) {{ el.click(); return true; }}
                return false;
            }})()"#
        ),
    )
    .await
}

/// Click nút Google "Tiếp tục / Continue / Cho phép / Allow / Tôi hiểu / I understand" (màn hình đồng ý OAuth hoặc Workspace).
async fn click_google_continue(page: &Page) -> bool {
    js_bool(
        page,
        r#"(() => {
            const re = /^(continue|tiếp tục|allow|cho phép|i understand|tôi hiểu|accept|chấp nhận|confirm|xác nhận)$/i;
            const el = [...document.querySelectorAll('button, [role="button"], input[type="submit"]')]
                .find(e => {
                    const label = (e.innerText || e.value || '').trim();
                    return re.test(label) && e.offsetParent !== null;
                });
            if (el) { el.click(); return true; }
            return false;
        })()"#
            .to_string(),
    )
    .await
}

// ---------------------------------------------------------------- bước 1: Google

async fn google_logged_in(page: &Page) -> bool {
    url_of(page).await.starts_with(GOOGLE_MYACCOUNT)
}

/// Google từ chối hẳn ("Trình duyệt hoặc ứng dụng này có thể không an toàn").
fn text_is_blocked(txt: &str) -> bool {
    txt.contains("may not be secure")
        || txt.contains("browser or app may not be secure")
        || txt.contains("không an toàn")
}

/// Google đòi xác minh danh tính (2FA / OTP / captcha) — cần người dùng tự làm.
fn text_is_challenge(txt: &str) -> bool {
    ["xác minh", "verify it's you", "xác nhận danh tính", "nhập mã", "enter the code",
     "2-step", "xác minh 2 bước", "try another way", "thử cách khác", "captcha"]
        .iter()
        .any(|k| txt.contains(k))
}

/// Trạng thái điền form Google, dùng chung cho trang đăng nhập và popup OAuth.
struct GoogleState {
    email_done: bool,
    password_done: bool,
    last_action: Instant,
    hinted: bool,
}

impl GoogleState {
    fn new() -> Self {
        Self { email_done: false, password_done: false, last_action: Instant::now(), hinted: false }
    }
}

/// Thực hiện một bước trên trang Google (điền email/mật khẩu, chọn tài khoản, bấm Tiếp tục).
/// Trả về true nếu vừa làm một hành động.
async fn google_step(page: &Page, cfg: &Config, st: &mut GoogleState) -> Result<bool> {
    // Giãn cách giữa 2 hành động để trang kịp chuyển.
    if st.last_action.elapsed() < Duration::from_secs(2) {
        return Ok(false);
    }
    let chooser = format!(r#"[data-identifier="{}" i], [data-email="{}" i]"#, cfg.email.trim(), cfg.email.trim());

    if !st.email_done && visible(page, G_EMAIL).await {
        say!("[Google] Nhập email...");
        fill_and_submit(page, G_EMAIL, cfg.email.trim()).await?;
        st.email_done = true;
        st.last_action = Instant::now();
        return Ok(true);
    }
    if !st.password_done && visible(page, G_PASSWORD).await {
        if cfg.password.trim().is_empty() {
            if !st.hinted {
                say!(">>> [Google] Chưa có mật khẩu trong cấu hình. Hãy tự nhập mật khẩu trên cửa sổ Chrome.");
                st.hinted = true;
            }
            return Ok(false);
        }
        say!("[Google] Nhập mật khẩu...");
        fill_and_submit(page, G_PASSWORD, cfg.password.trim()).await?;
        st.password_done = true;
        st.last_action = Instant::now();
        return Ok(true);
    }
    if visible(page, &chooser).await {
        say!("[Google] Chọn tài khoản {}...", cfg.email.trim());
        let _ = click(page, &chooser).await;
        st.last_action = Instant::now();
        return Ok(true);
    }
    if click_google_continue(page).await {
        say!("[Google] Bấm 'Tiếp tục'...");
        st.last_action = Instant::now();
        return Ok(true);
    }
    Ok(false)
}

/// Đăng nhập Google trực tiếp (accounts.google.com) và lưu phiên vào profile.
async fn google_login(browser: &Browser, cfg: &Config, stop: &mut watch::Receiver<bool>) -> Result<()> {
    say!("[Google] Mở trang đăng nhập...");
    let page = stealth_page(browser, GOOGLE_SIGNIN).await?;
    sleep(Duration::from_secs(3)).await;
    if google_logged_in(&page).await {
        say!("[Google] Profile đã đăng nhập sẵn.");
        return Ok(());
    }

    let deadline = Instant::now() + Duration::from_secs(cfg.manual_timeout_secs);
    let mut st = GoogleState::new();
    loop {
        if google_logged_in(&page).await {
            say!("[Google] Đăng nhập thành công, đã lưu vào profile.");
            return Ok(());
        }
        if *stop.borrow() {
            bail!("Đã dừng theo yêu cầu");
        }
        if Instant::now() > deadline {
            bail!("[Google] Hết {}s mà chưa đăng nhập xong", cfg.manual_timeout_secs);
        }

        let txt = page_text(&page).await;
        if text_is_blocked(&txt) {
            let shot = cfg.base_dir.join("google_debug.png");
            let _ = page.save_screenshot(ScreenshotParams::builder().build(), &shot).await;
            bail!(
                "[Google] Vẫn bị chặn 'trình duyệt không an toàn' dù đã dùng Chrome thật + stealth (ảnh: {}). \
                 Có thể cần đăng nhập tay hoặc tài khoản đang bị Google theo dõi.",
                shot.display()
            );
        }

        let acted = google_step(&page, cfg, &mut st).await.unwrap_or(false);
        if !acted && text_is_challenge(&txt) && !st.hinted {
            say!(
                ">>> [Google] Google đòi xác minh danh tính (2FA/OTP). Hãy tự xử lý trên cửa sổ Chrome (còn tối đa {}s).",
                deadline.saturating_duration_since(Instant::now()).as_secs()
            );
            st.hinted = true;
        }
        sleep(Duration::from_secs(1)).await;
    }
}

/// Đảm bảo có phiên Google trong profile (đăng nhập nếu cần).
async fn ensure_google(browser: &Browser, cfg: &Config, stop: &mut watch::Receiver<bool>) -> Result<()> {
    google_login(browser, cfg, stop).await
}

// ---------------------------------------------------------------- bước 2: wavespeed

/// [Suy luận] Khi chưa đăng nhập, trang có link /sign-in hiển thị; đăng nhập rồi thì không.
async fn wavespeed_logged_in(page: &Page) -> bool {
    let url = url_of(page).await;
    if !url.starts_with("https://wavespeed.ai") || url.contains("/sign-in") {
        return false;
    }
    !js_bool(
        page,
        r#"(() => [...document.querySelectorAll('a[href*="/sign-in"]')]
                .some(e => e.offsetParent !== null))()"#
            .to_string(),
    )
    .await
}

async fn wavespeed_login(browser: &Browser, cfg: &Config, stop: &mut watch::Receiver<bool>) -> Result<()> {
    say!("[wavespeed] Mở {WAVESPEED_URL}");
    let page = stealth_page(browser, WAVESPEED_URL).await?;
    sleep(Duration::from_secs(5)).await;
    if wavespeed_logged_in(&page).await {
        say!("[wavespeed] Đã đăng nhập sẵn.");
        return Ok(());
    }

    page.goto(WAVESPEED_SIGNIN).await?;
    // Nút Google bị disabled cho tới khi ô Cloudflare "Xác minh bạn là con người" được tích.
    if wait_visible(&page, WS_GOOGLE_BTN, Duration::from_secs(15)).await.is_err() {
        say!(
            ">>> [wavespeed] Hãy tự tích ô Cloudflare 'Xác minh bạn là con người' trên cửa sổ Chrome. \
             Tool sẽ tự bấm 'Đăng nhập bằng Google' ngay khi nút bật lên (chờ tối đa {}s).",
            cfg.manual_timeout_secs
        );
        if let Err(e) =
            wait_visible(&page, WS_GOOGLE_BTN, Duration::from_secs(cfg.manual_timeout_secs)).await
        {
            let shot = cfg.base_dir.join("wavespeed_debug.png");
            let _ = page.save_screenshot(ScreenshotParams::builder().build(), &shot).await;
            return Err(e).context(format!(
                "[wavespeed] Nút 'Đăng nhập bằng Google' không bật lên (ảnh: {})",
                shot.display()
            ));
        }
    }
    say!("[wavespeed] Bấm 'Đăng nhập bằng Google'...");
    click(&page, WS_GOOGLE_BTN).await?;

    let deadline = Instant::now() + Duration::from_secs(cfg.manual_timeout_secs);
    let mut st = GoogleState::new();
    let mut ok_streak = 0;

    loop {
        if *stop.borrow() {
            bail!("Đã dừng theo yêu cầu");
        }
        if Instant::now() > deadline {
            bail!("[wavespeed] Hết {}s mà chưa đăng nhập xong", cfg.manual_timeout_secs);
        }

        // Google có thể mở trong cùng tab hoặc popup: xử lý mọi tab accounts.google.com.
        for p in browser.pages().await.unwrap_or_default() {
            if !url_of(&p).await.contains("accounts.google.com") {
                continue;
            }
            let txt = page_text(&p).await;
            if text_is_blocked(&txt) {
                say!(">>> [wavespeed] Google báo 'trình duyệt không an toàn'. Hãy tự đăng nhập trên cửa sổ Chrome.");
                st.hinted = true;
            } else {
                let acted = google_step(&p, cfg, &mut st).await.unwrap_or(false);
                if !acted && text_is_challenge(&txt) && !st.hinted {
                    say!(">>> [wavespeed] Google đòi xác minh danh tính. Hãy tự xử lý trên cửa sổ Chrome.");
                    st.hinted = true;
                }
            }
        }

        if wavespeed_logged_in(&page).await {
            ok_streak += 1;
            if ok_streak >= 2 {
                say!("[wavespeed] Đăng nhập thành công: {}", url_of(&page).await);
                return Ok(());
            }
        } else {
            ok_streak = 0;
        }
        sleep(Duration::from_secs(1)).await;
    }
}

// ---------------------------------------------------------------- happywan

/// [Suy luận] Khi chưa đăng nhập, trang có nút "Log in"; đăng nhập rồi thì nút đó biến mất.
async fn happywan_logged_in(page: &Page) -> bool {
    let url = url_of(page).await;
    // Phải thực sự đang ở trên happywan.com (không tính URL Google có chứa redirect_uri=happywan.com),
    // và đã rời trang callback.
    let on_happywan = url.starts_with("https://www.happywan.com") || url.starts_with("https://happywan.com");
    if !on_happywan || url.contains("/google/callback") {
        return false;
    }
    // Đã đăng nhập: không còn nút "Log in" hiển thị, và hộp thoại đăng nhập đã đóng.
    let has_login = js_bool(
        page,
        r#"(() => {
            const byLabel = [...document.querySelectorAll('[aria-label]')]
                .some(e => e.offsetParent !== null && /^(log in|sign in|đăng nhập)$/i.test(e.getAttribute('aria-label') || ''));
            const byText = [...document.querySelectorAll('button, a, [role="button"]')]
                .some(e => e.offsetParent !== null && /sign in with google|sign in with email/i.test(e.innerText || ''));
            return byLabel || byText;
        })()"#
            .to_string(),
    )
    .await;
    !has_login
}

async fn happywan_login(browser: &Browser, cfg: &Config, stop: &mut watch::Receiver<bool>) -> Result<()> {
    say!("[happywan] Mở {HAPPYWAN_URL}");
    let page = stealth_page(browser, HAPPYWAN_URL).await?;
    sleep(Duration::from_secs(6)).await;
    if happywan_logged_in(&page).await {
        say!("[happywan] Đã đăng nhập sẵn.");
        return Ok(());
    }

    // CHỈ thử một lần sạch: mở hộp thoại -> bấm Google -> để OAuth chạy.
    // (Không bấm lại liên tục, tránh gây nhiễu state hoặc bị happywan tạm khoá.)
    if click_by_text(&page, "log in").await || click_by_text(&page, "đăng nhập").await {
        say!("[happywan] Mở hộp thoại đăng nhập...");
        sleep(Duration::from_secs(2)).await;
    }
    if click_by_text(&page, "sign in with google").await
        || click_by_text(&page, "đăng nhập bằng google").await
    {
        say!("[happywan] Bấm 'Sign in with Google'...");
    } else {
        bail!("[happywan] Không tìm thấy nút 'Sign in with Google'");
    }

    // Theo dõi OAuth: chỉ xử lý các trang Google; không bấm lại nút happywan.
    let deadline = Instant::now() + Duration::from_secs(cfg.manual_timeout_secs);
    let mut st = GoogleState::new();
    let mut last_url = String::new();
    let mut saw_callback = false;
    let mut ok_streak = 0;

    loop {
        if *stop.borrow() {
            bail!("Đã dừng theo yêu cầu");
        }
        if Instant::now() > deadline {
            bail!("[happywan] Hết {}s mà chưa đăng nhập xong", cfg.manual_timeout_secs);
        }

        let cur = url_of(&page).await;
        if cur != last_url {
            say!("[happywan] URL: {cur}");
            if cur.contains("/google/callback") {
                saw_callback = true;
            }
            // Đã qua callback mà lại về /login => happywan từ chối. Đọc thông báo rồi dừng.
            if saw_callback && cur.contains("happywan.com/login") {
                sleep(Duration::from_secs(2)).await;
                let t = page_text(&page).await;
                let snippet: String =
                    t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect();
                bail!(
                    "[happywan] happywan từ chối đăng nhập (đã nhận mã OAuth hợp lệ nhưng trả về /login). \
                     Thông báo trang: \"{snippet}\". Tài khoản này có thể chưa được đăng ký trên happywan, \
                     hoặc happywan đang tạm khoá do thử nhiều lần."
                );
            }
            last_url = cur;
        }

        // Xử lý trang Google (chọn tài khoản / bấm Tiếp tục / xác minh).
        for p in browser.pages().await.unwrap_or_default() {
            if !url_of(&p).await.contains("accounts.google.com") {
                continue;
            }
            let txt = page_text(&p).await;
            if text_is_blocked(&txt) {
                say!(">>> [happywan] Google báo 'trình duyệt không an toàn'. Hãy tự xử lý trên cửa sổ Chrome.");
                st.hinted = true;
            } else {
                let acted = google_step(&p, cfg, &mut st).await.unwrap_or(false);
                if !acted && text_is_challenge(&txt) && !st.hinted {
                    say!(">>> [happywan] Google đòi xác minh danh tính. Hãy tự xử lý trên cửa sổ Chrome.");
                    st.hinted = true;
                }
            }
        }

        if happywan_logged_in(&page).await {
            ok_streak += 1;
            if ok_streak >= 2 {
                say!("[happywan] Đăng nhập thành công: {}", url_of(&page).await);
                return Ok(());
            }
        } else {
            ok_streak = 0;
        }
        sleep(Duration::from_secs(1)).await;
    }
}

async fn fal_logged_in(page: &Page) -> bool {
    let url = url_of(page).await;
    // Phải đang ở trên fal.ai và không phải trang đăng nhập.
    if !url.starts_with("https://fal.ai") {
        return false;
    }
    if url.contains("/login") || url.contains("/sign-in") || url.contains("/auth") {
        return false;
    }
    // Đã đăng nhập: không còn nút "Sign in / Log in / Continue with Google".
    let has_login = js_bool(
        page,
        r#"(() => {
            return [...document.querySelectorAll('button, a, [role="button"]')]
                .some(e => e.offsetParent !== null
                    && /^(sign in|log in|đăng nhập)$|continue with google|sign in with google|sign up/i.test((e.innerText || '').trim()));
        })()"#
            .to_string(),
    )
    .await;
    !has_login
}

/// Số lần tối đa thử bấm "Continue with Google" trước khi dừng (chống spam khi login hỏng).
const MAX_OAUTH: u32 = 4;

/// Chuyển chuỗi (email) thành tên file an toàn.
fn safe_name(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

/// Lấy text của các banner lỗi (toast/alert) hiển thị trên trang fal, nếu có.
async fn fal_error_text(page: &Page) -> String {
    page.evaluate_expression(
        r#"(() => {
            const sel = '[role="alert"], [class*="error" i], [class*="destructive" i], [class*="toast" i]';
            const t = [...document.querySelectorAll(sel)]
                .map(e => (e.innerText || '').trim())
                .filter(Boolean);
            return [...new Set(t)].join(' | ').slice(0, 300);
        })()"#,
    )
    .await
    .ok()
    .and_then(|v| v.into_value::<String>().ok())
    .unwrap_or_default()
}

/// Đăng nhập fal.ai bằng Google (OAuth) trên profile đã có sẵn phiên Google — giống happywan.
async fn fal_login(browser: &Browser, cfg: &Config, stop: &mut watch::Receiver<bool>) -> Result<()> {
    say!("[fal] Mở {FAL_URL}");
    let page = stealth_page(browser, FAL_URL).await?;
    sleep(Duration::from_secs(6)).await;
    if fal_logged_in(&page).await {
        say!("[fal] Đã đăng nhập sẵn.");
        return Ok(());
    }

    // Dẹp banner cookie (ưu tiên từ chối không-thiết-yếu cho riêng tư).
    if click_by_text(&page, "reject all").await
        || click_by_text(&page, "reject non-essential").await
        || click_by_text(&page, "only necessary").await
        || click_by_text(&page, "decline").await
    {
        say!("[fal] Từ chối cookie không thiết yếu.");
        sleep(Duration::from_secs(1)).await;
    }
    // Bấm 'Continue with Google'.
    if click_by_text(&page, "continue with google").await
        || click_by_text(&page, "sign in with google").await
        || click_by_text(&page, "sign up with google").await
    {
        say!("[fal] Bấm 'Continue with Google'...");
    } else {
        say!("[fal] Chưa thấy nút Google — sẽ thử lại trong vòng lặp.");
    }

    let deadline = Instant::now() + Duration::from_secs(cfg.manual_timeout_secs);
    let mut st = GoogleState::new();
    let mut last_url = String::new();
    let mut last_click = Instant::now();
    let mut ok_streak = 0;
    let mut oauth_attempts: u32 = 1; // đã bấm 1 lần ở trên
    let mut tried_signup = false;
    let mut silent_retries: u32 = 0;

    loop {
        if *stop.borrow() {
            bail!("Đã dừng theo yêu cầu");
        }
        if Instant::now() > deadline {
            bail!("[fal] Hết {}s mà chưa đăng nhập xong", cfg.manual_timeout_secs);
        }

        let cur = url_of(&page).await;
        if cur != last_url {
            say!("[fal] URL: {cur}");
            last_url = cur;
        }

        // Xử lý trang Google (chọn tài khoản / bấm Tiếp tục / xác minh).
        let mut google_seen = false;
        for p in browser.pages().await.unwrap_or_default() {
            if !url_of(&p).await.contains("accounts.google.com") {
                continue;
            }
            google_seen = true;
            let txt = page_text(&p).await;
            if text_is_blocked(&txt) {
                // Chặn cứng "trình duyệt không an toàn": không tự vượt được → dừng, không spam.
                let shot = cfg
                    .base_dir
                    .join(format!("fal_google_blocked_{}.png", safe_name(cfg.email.trim())));
                let _ = p.save_screenshot(ScreenshotParams::builder().build(), &shot).await;
                bail!(
                    "[fal] Google chặn 'trình duyệt không an toàn' khi đăng nhập {}. \
                     Hãy đăng nhập Google TAY một lần cho profile này rồi chạy lại. Ảnh: {}",
                    cfg.email.trim(),
                    shot.display()
                );
            }
            let acted = google_step(&p, cfg, &mut st).await.unwrap_or(false);
            if !acted && text_is_challenge(&txt) && !st.hinted {
                say!(">>> [fal] Google đòi xác minh danh tính (2FA/OTP). Hãy tự xử lý trên cửa sổ Chrome — tool sẽ chờ, KHÔNG bấm lại.");
                st.hinted = true;
            }
        }

        // Nếu không ở Google, chưa đăng nhập: thử bấm nút đăng nhập/Google (4s/lần, có giới hạn).
        if !google_seen && !fal_logged_in(&page).await && last_click.elapsed() > Duration::from_secs(4)
        {
            if oauth_attempts >= MAX_OAUTH {
                let err = fal_error_text(&page).await;
                if err.is_empty() && !last_url.contains("error=") && silent_retries < 2 {
                    silent_retries += 1;
                    oauth_attempts = 0;
                    say!("[fal] Bị đẩy về màn hình login chính (không có thông báo lỗi) — tự log lại (lần {silent_retries}/2)...");
                } else {
                    // Đã thử đủ số lần mà vẫn quay về fal chưa đăng nhập → dừng, chụp lỗi (không spam).
                    let shot = cfg
                        .base_dir
                        .join(format!("fal_login_error_{}.png", safe_name(cfg.email.trim())));
                    let _ = page.save_screenshot(ScreenshotParams::builder().build(), &shot).await;
                    bail!(
                        "[fal] Đăng nhập thất bại sau {MAX_OAUTH} lần thử ({}){}. Ảnh: {}",
                        cfg.email.trim(),
                        if err.is_empty() {
                            String::new()
                        } else {
                            format!(" — fal báo: \"{err}\"")
                        },
                        shot.display()
                    );
                }
            }
            if !tried_signup
                && (last_url.contains("error=") || last_url.contains("/login"))
                && (click_by_text(&page, "sign up").await
                    || click_by_text(&page, "create account").await)
            {
                tried_signup = true;
                say!("[fal] Login không vào được — chuyển sang bấm 'Sign up'...");
                last_click = Instant::now();
            }
            if click_by_text(&page, "continue with google").await
                || click_by_text(&page, "sign up with google").await
                || click_by_text(&page, "sign in with google").await
            {
                oauth_attempts += 1;
                say!("[fal] Bấm 'Continue with Google' (lần {oauth_attempts}/{MAX_OAUTH})...");
                last_click = Instant::now();
            } else if click_by_text(&page, "sign in").await || click_by_text(&page, "log in").await {
                say!("[fal] Mở đăng nhập...");
                last_click = Instant::now();
            }
        }

        if fal_logged_in(&page).await {
            ok_streak += 1;
            if ok_streak >= 2 {
                say!("[fal] Đăng nhập thành công: {}", url_of(&page).await);
                return Ok(());
            }
        } else {
            ok_streak = 0;
        }
        sleep(Duration::from_secs(1)).await;
    }
}

/// Đăng nhập HappyWan, đợi NGƯỜI DÙNG tự bấm "tạo video" trên cửa sổ Chrome (bắt buộc, để qua
/// anti-bot Alibaba `bx-ua` — click tự động bị chặn RGV587), rồi TỰ ĐỘNG: bắt taskId từ
/// `POST /api/v2/tasks`, theo dõi trạng thái qua chính traffic poll của frontend
/// (`gw.happyhorse.com/api/task/{id}`), và khi SUCCEEDED thì tải mp4 về (ưu tiên bản 720p
/// transcode bền) theo `video_out_path`.
async fn happywan_capture(
    browser: &Browser,
    cfg: &Config,
    stop: &mut watch::Receiver<bool>,
) -> Result<()> {
    use chromiumoxide::cdp::browser_protocol::network::{
        EnableParams, EventResponseReceived, GetResponseBodyParams,
    };
    use std::sync::Arc;

    // Đảm bảo đã đăng nhập.
    happywan_login(browser, cfg, stop).await?;

    // Lấy tab happywan hiện tại.
    let mut page = None;
    for p in browser.pages().await.unwrap_or_default() {
        if url_of(&p).await.contains("happywan.com") {
            page = Some(p);
            break;
        }
    }
    let page = page.context("Không tìm thấy tab happywan sau khi đăng nhập")?;

    let _ = page.execute(EnableParams::default()).await;

    fn is_backend(u: &str) -> bool {
        (u.contains("happyhorse.com/api")
            || u.contains("aorizon.com/api")
            || u.contains("happyshrimp.cn/api"))
            && !u.contains("fourier.")
    }

    // Trạng thái dùng chung giữa listener và vòng chờ.
    let task_id: Arc<Mutex<Option<i64>>> = Arc::new(Mutex::new(None));
    let durable_url: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None)); // 720p/480p ?v=2 (bền)
    let signed_url: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None)); // resultVideoUrl auth_key

    if let Ok(mut res) = page.event_listener::<EventResponseReceived>().await {
        let page_body = page.clone();
        let task_id = task_id.clone();
        let durable_url = durable_url.clone();
        let signed_url = signed_url.clone();
        tokio::spawn(async move {
            while let Some(ev) = res.next().await {
                let u = ev.response.url.clone();
                if !is_backend(&u) {
                    continue;
                }
                let lu = u.to_lowercase();
                let is_create = lu.contains("/api/v2/tasks") && !lu.contains("/price");
                // Chỉ cần body cho: tạo task (lấy id) + endpoint trạng thái/danh sách.
                let want = is_create || lu.contains("/task/") || lu.contains("workspace");
                if !want {
                    continue;
                }
                let rid = ev.request_id.clone();
                let p = page_body.clone();
                let task_id = task_id.clone();
                let durable_url = durable_url.clone();
                let signed_url = signed_url.clone();
                tokio::spawn(async move {
                    sleep(Duration::from_millis(400)).await;
                    let body = match p.execute(GetResponseBodyParams::new(rid)).await {
                        Ok(b) => b.body.clone(),
                        Err(_) => return,
                    };
                    // taskId từ response TẠO TASK thành công (bỏ qua lần RGV587 success:false).
                    if is_create
                        && task_id.lock().unwrap().is_none()
                        && body.contains("\"success\":true")
                    {
                        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) {
                            if let Some(id) = v
                                .get("data")
                                .and_then(|d| d.get("id"))
                                .and_then(|i| i.as_i64())
                            {
                                *task_id.lock().unwrap() = Some(id);
                                log_line(format!("[happywan] Đã tạo task, taskId={id}"));
                            }
                        }
                    }
                    // URL mp4 khi SUCCEEDED.
                    if let Some((url, durable)) = find_hw_mp4(&body) {
                        if durable {
                            let mut slot = durable_url.lock().unwrap();
                            if slot.is_none() {
                                log_line("[happywan] Bắt được URL video bền (transcode).".to_string());
                            }
                            *slot = Some(url);
                        } else {
                            let mut slot = signed_url.lock().unwrap();
                            if slot.is_none() {
                                log_line("[happywan] Bắt được URL video (link ký).".to_string());
                            }
                            *slot = Some(url);
                        }
                    }
                });
            }
        });
    }

    say!(">>> [happywan] HÃY GÕ PROMPT + BẤM NÚT TẠO VIDEO trên cửa sổ Chrome (bước này phải làm tay để qua anti-bot). Rồi để yên — tool tự poll trạng thái và tải video khi xong.");

    // Chờ URL video. Ưu tiên bản bền; nếu chỉ có link ký thì chờ thêm chút cho bản bền xuất hiện.
    let deadline = Instant::now() + Duration::from_secs(cfg.manual_timeout_secs.max(900));
    let mut signed_since: Option<Instant> = None;
    let mut chosen: Option<String> = None;
    let mut last_log = Instant::now();
    loop {
        if *stop.borrow() {
            bail!("Đã dừng theo yêu cầu");
        }
        if Instant::now() > deadline {
            break;
        }
        let d = durable_url.lock().unwrap().clone();
        if let Some(u) = d {
            chosen = Some(u);
            break;
        }
        let s = signed_url.lock().unwrap().clone();
        if let Some(u) = s {
            if signed_since.is_none() {
                signed_since = Some(Instant::now());
            }
            // Chờ tối đa 12s xem có bản transcode bền không, rồi mới dùng link ký.
            if signed_since.unwrap().elapsed() > Duration::from_secs(12) {
                chosen = Some(u);
                break;
            }
        }
        if last_log.elapsed() > Duration::from_secs(20) {
            let tid = *task_id.lock().unwrap();
            match tid {
                Some(id) => say!("[happywan] Đang chờ video sinh xong (taskId={id})..."),
                None => say!("[happywan] Đang chờ bạn bấm tạo video..."),
            }
            last_log = Instant::now();
        }
        sleep(Duration::from_secs(2)).await;
    }

    let mp4 = chosen.context("[happywan] Hết giờ mà chưa bắt được URL video (task chưa SUCCEEDED?)")?;
    say!("[happywan] URL video: {mp4}");

    // Tên file theo cấu hình (dùng taskId làm {chat}).
    let tid_str = task_id
        .lock()
        .unwrap()
        .map(|i| i.to_string())
        .unwrap_or_else(|| "happywan".to_string());

    say!("[happywan] Đang tải video...");
    let client = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .build()?;
    let bytes = client
        .get(&mp4)
        .header("referer", "https://www.happywan.com/")
        .send()
        .await
        .context("Tải mp4 thất bại")?
        .bytes()
        .await
        .context("Đọc bytes mp4 thất bại")?;
    let file = video_out_path(cfg, &tid_str);
    std::fs::write(&file, &bytes).with_context(|| format!("Không ghi được {}", file.display()))?;
    say!(
        "[happywan] ✅ Đã lưu video {} ({} KB)",
        file.display(),
        bytes.len() / 1024
    );
    Ok(())
}


/// RECON: login HappyWan rồi ghi lại MỌI request backend (GET/POST) + body, KHÔNG bấm tạo
/// (không tốn credit). Mục đích: lộ endpoint danh sách/trạng thái task + field URL mp4.
/// Người dùng bấm vào mục video/lịch sử trên cửa sổ Chrome để kích hoạt các API đó.
async fn happywan_inspect(
    browser: &Browser,
    cfg: &Config,
    stop: &mut watch::Receiver<bool>,
) -> Result<()> {
    use chromiumoxide::cdp::browser_protocol::network::{
        EnableParams, EventRequestWillBeSent, EventResponseReceived, GetRequestPostDataParams,
        GetResponseBodyParams,
    };

    happywan_login(browser, cfg, stop).await?;

    let mut page = None;
    for p in browser.pages().await.unwrap_or_default() {
        if url_of(&p).await.contains("happywan.com") {
            page = Some(p);
            break;
        }
    }
    let page = page.context("Không tìm thấy tab happywan sau khi đăng nhập")?;
    let _ = page.execute(EnableParams::default()).await;

    fn is_backend(u: &str) -> bool {
        (u.contains("happyhorse.com/api")
            || u.contains("aorizon.com/api")
            || u.contains("happyshrimp.cn/api"))
            && !u.contains("fourier.")
    }
    // Endpoint có khả năng liên quan tới video/task (để log cả body response).
    fn worth_body(u: &str) -> bool {
        let l = u.to_lowercase();
        ["task", "video", "work", "record", "history", "mine", "result", "detail", "query",
         "page", "list", "generat", "/my", "creation", "status"]
            .iter()
            .any(|k| l.contains(k))
    }

    if let Ok(mut reqs) = page.event_listener::<EventRequestWillBeSent>().await {
        let page_req = page.clone();
        tokio::spawn(async move {
            while let Some(ev) = reqs.next().await {
                let u = ev.request.url.clone();
                if !is_backend(&u) {
                    continue;
                }
                let m = ev.request.method.clone();
                log_line(format!("[REQ] {m} {u}"));
                if ev.request.has_post_data == Some(true) {
                    let rid = ev.request_id.clone();
                    let p = page_req.clone();
                    let url_full = u.clone();
                    tokio::spawn(async move {
                        for d in [150u64, 500, 1200] {
                            sleep(Duration::from_millis(d)).await;
                            if let Ok(r) = p.execute(GetRequestPostDataParams::new(rid.clone())).await
                            {
                                let full = r.post_data.clone();
                                let body: String = full.chars().take(1200).collect();
                                log_line(format!("      payload: {body}"));
                                append_capture("REQ", &url_full, &full);
                                break;
                            }
                        }
                    });
                }
            }
        });
    }

    if let Ok(mut res) = page.event_listener::<EventResponseReceived>().await {
        let page_body = page.clone();
        tokio::spawn(async move {
            while let Some(ev) = res.next().await {
                let u = ev.response.url.clone();
                if !is_backend(&u) {
                    continue;
                }
                log_line(format!("[RES] {} {}", ev.response.status, u));
                if worth_body(&u) {
                    let rid = ev.request_id.clone();
                    let p = page_body.clone();
                    let url_full = u.clone();
                    tokio::spawn(async move {
                        sleep(Duration::from_millis(900)).await;
                        if let Ok(b) = p.execute(GetResponseBodyParams::new(rid)).await {
                            let body: String = b.body.chars().take(1800).collect();
                            log_line(format!("      body: {body}"));
                            append_capture("RES", &url_full, &b.body);
                        }
                    });
                }
            }
        });
    }

    say!(">>> [happywan-inspect] Đang GHI API. Hãy BẤM vào mục video/lịch sử (My works / Creations) của bạn trên cửa sổ Chrome để tool bắt endpoint danh sách + URL mp4.");
    let deadline = Instant::now() + Duration::from_secs(cfg.manual_timeout_secs.max(180));
    loop {
        if *stop.borrow() {
            break;
        }
        if Instant::now() > deadline {
            say!("[happywan-inspect] Hết giờ ghi.");
            break;
        }
        sleep(Duration::from_secs(1)).await;
    }
    Ok(())
}

/// Chọn model trong dropdown fal: bấm nút "Free: N videos..." ở góc phải rồi chọn mục model
/// có tên bắt đầu bằng `model`. Trả về mô tả để log.
async fn fal_select_model(page: &Page, model: &str) -> String {
    let want = serde_json::to_string(&model.to_lowercase()).unwrap();
    let script = format!(
        r#"(async () => {{
            const sleep = ms => new Promise(r => setTimeout(r, ms));
            const want = {want};
            const trig = [...document.querySelectorAll('button,[role="button"]')]
                .find(b => /videos?.*images?.*left/i.test((b.getAttribute('aria-label')||'') + ' ' + (b.innerText||'')));
            if (!trig) return 'no-trigger';
            trig.click();
            await sleep(2200);
            // Mục model: phần tử nhỏ nhất có text bắt đầu bằng tên model.
            let cand = [...document.querySelectorAll('li,[role="menuitem"],[role="menuitemradio"],[role="option"],button,a,div')]
                .filter(e => e.offsetParent)
                .filter(e => (e.innerText||'').trim().toLowerCase().startsWith(want));
            cand.sort((a,b) => (a.innerText||'').length - (b.innerText||'').length);
            const el = cand[0];
            if (!el) {{ trig.click(); return 'model-not-found'; }}
            const clickable = el.querySelector('button,[role="button"],a,[role="menuitemradio"],[role="option"]') || el;
            clickable.click();
            await sleep(1300);
            return 'selected:' + (el.innerText||'').trim().replace(/\s+/g,' ').slice(0,45);
        }})()"#
    );
    eval_json(page, script)
        .await
        .ok()
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_else(|| "eval-fail".to_string())
}

/// Điền prompt vào ô soạn của fal /agent (contenteditable React). Dùng execCommand để
/// framework nhận giá trị (nếu chỉ set textContent, nút Send sẽ không bật). Trả về mô tả để log.
async fn fal_fill_prompt(page: &Page, prompt: &str) -> String {
    let p_js = serde_json::to_string(prompt).unwrap();
    page.evaluate_expression(format!(
        r#"(() => {{
            const txt = {p_js};
            const el = document.querySelector('[contenteditable="true"], textarea, [role="textbox"]');
            if (!el) return 'no-editor';
            el.focus();
            if (el.tagName === 'TEXTAREA' || el.tagName === 'INPUT') {{
                const proto = el.tagName === 'TEXTAREA' ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
                const setter = Object.getOwnPropertyDescriptor(proto, 'value').set;
                setter.call(el, txt);
                el.dispatchEvent(new Event('input', {{bubbles:true}}));
                return 'filled-textarea';
            }}
            // contenteditable: chọn hết nội dung cũ rồi chèn bằng execCommand (React/Lexical nhận).
            const sel = window.getSelection();
            sel.removeAllRanges();
            const range = document.createRange();
            range.selectNodeContents(el);
            sel.addRange(range);
            document.execCommand('insertText', false, txt);
            // Dự phòng nếu vẫn trống.
            if (!(el.innerText || '').trim()) {{
                el.textContent = txt;
                el.dispatchEvent(new InputEvent('input', {{bubbles:true, inputType:'insertText', data:txt}}));
            }}
            return 'filled-ce:' + (el.innerText || '').trim().length + 'c';
        }})()"#
    ))
    .await
    .ok()
    .and_then(|v| v.into_value::<String>().ok())
    .unwrap_or_default()
}

/// Bấm nút gửi THẬT: `button[aria-label="Send message"]` (type=submit). Nút này bị disabled
/// khi editor trống, nên chờ tới khi nó bật rồi mới click (tối đa ~12s). Trả về mô tả để log.
async fn fal_click_send(page: &Page) -> String {
    for _ in 0..12 {
        let r = page
            .evaluate_expression(
                r#"(() => {
                    const b = document.querySelector('button[aria-label="Send message"]')
                           || document.querySelector('form button[type="submit"]')
                           || document.querySelector('button[type="submit"]');
                    if (!b) return 'no-send';
                    if (b.disabled || b.getAttribute('aria-disabled') === 'true') return 'disabled';
                    b.click();
                    const r = b.getBoundingClientRect();
                    return 'clicked @' + Math.round(r.left) + ',' + Math.round(r.top);
                })()"#,
            )
            .await
            .ok()
            .and_then(|v| v.into_value::<String>().ok())
            .unwrap_or_default();
        if r.starts_with("clicked") || r == "no-send" {
            return r;
        }
        sleep(Duration::from_millis(900)).await;
    }
    "disabled-timeout (editor chưa nhận prompt?)".to_string()
}

/// Soi DOM trang /agent: liệt kê nút (text/aria/title/type/testid/rect), editor, gợi ý model.
async fn fal_inspect(browser: &Browser, cfg: &Config, stop: &mut watch::Receiver<bool>) -> Result<()> {
    fal_login(browser, cfg, stop).await?;
    let mut page = None;
    for p in browser.pages().await.unwrap_or_default() {
        if url_of(&p).await.starts_with("https://fal.ai") {
            page = Some(p);
            break;
        }
    }
    let page = page.context("Không tìm thấy tab fal")?;
    if !url_of(&page).await.contains("/agent") {
        let _ = page.goto("https://fal.ai/agent").await;
        sleep(Duration::from_secs(6)).await;
    }
    let dump = eval_json(
        &page,
        r#"(async () => {
            const sleep = ms => new Promise(r => setTimeout(r, ms));
            // Nút "camera + số video free" ở góc phải mở dropdown model.
            const trigger = [...document.querySelectorAll('button,[role="button"]')]
                .find(b => /videos?.*images?.*left/i.test(b.getAttribute('aria-label') || '')
                        || /videos?.*images?.*left/i.test(b.innerText || ''));
            let opened = false;
            if (trigger) { trigger.click(); opened = true; await sleep(1600); }
            // Các mục trong dropdown (menu/option) có vẻ là model.
            const items = [...document.querySelectorAll('[role="menuitem"],[role="menuitemradio"],[role="option"],[role="radio"],button,a,li,div')]
                .filter(e => e.offsetParent)
                .map(e => ({
                    tag: e.tagName,
                    role: e.getAttribute('role') || '',
                    aria: e.getAttribute('aria-label') || '',
                    text: (e.innerText || '').trim().replace(/\s+/g, ' ').slice(0, 70),
                }))
                .filter(e => e.text && /h3|minimax|hailuo|veo|kling|wan|seedance|text to video|image to video/i.test(e.text + ' ' + e.aria));
            // Loại trùng.
            const seen = new Set();
            const uniq = items.filter(i => { const k = i.text; if (seen.has(k)) return false; seen.add(k); return true; });
            return JSON.stringify({
                trigger: trigger ? (trigger.getAttribute('aria-label') || trigger.innerText) : null,
                opened,
                modelItems: uniq,
            }, null, 1);
        })()"#
            .to_string(),
    )
    .await?;
    let text = dump.as_str().unwrap_or("(không đọc được)");
    say!("[fal-inspect] ==== DOM /agent ====");
    for chunk in text.as_bytes().chunks(1200) {
        say!("{}", String::from_utf8_lossy(chunk));
    }
    say!("[fal-inspect] ==== hết ====");
    Ok(())
}

/// Chờ bắt chatId từ slot (do listener điền từ request thật) hoặc từ URL /agent/<id>.
async fn fal_wait_chat_id(
    page: &Page,
    slot: &std::sync::Arc<Mutex<Option<String>>>,
    stop: &mut watch::Receiver<bool>,
    secs: u64,
) -> Result<String> {
    let id_deadline = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < id_deadline {
        if *stop.borrow() {
            bail!("Đã dừng theo yêu cầu");
        }
        if let Some(c) = slot.lock().unwrap().clone() {
            return Ok(c);
        }
        let u = url_of(page).await;
        if let Some(rest) = u.strip_prefix("https://fal.ai/agent/") {
            let id: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect();
            if id.len() >= 16 {
                return Ok(id);
            }
        }
        sleep(Duration::from_secs(1)).await;
    }
    bail!("Không bắt được chatId sau khi bấm gửi (app chưa gửi request?)")
}

/// Chờ video sinh xong (poll getMediaPage trong trang đã đăng nhập) rồi tải mp4 về.
/// Dùng chung cho fal-capture (bấm thật) và fal-api (gọi thẳng).
async fn fal_poll_and_download(
    page: &Page,
    chat_id: &str,
    deadline: Instant,
    stop: &mut watch::Receiver<bool>,
    cfg: &Config,
) -> Result<()> {
    say!("[fal] Đang chờ video sinh xong (poll getMediaPage, chatId={chat_id})...");
    let cid_js = serde_json::to_string(chat_id).unwrap();
    let mut mp4 = String::new();
    while Instant::now() < deadline {
        if *stop.borrow() {
            bail!("Đã dừng theo yêu cầu");
        }
        let v = eval_json(
            page,
            format!(
                r#"(async () => {{
                    try {{
                        const input = encodeURIComponent(JSON.stringify({{"0":{{"json":{{"chatId":{cid_js},"limit":48}}}}}}));
                        const r = await fetch('/api/trpc/chat.getMediaPage?batch=1&input='+input, {{credentials:'include'}});
                        const t = await r.text();
                        const m = t.match(/https?:\/\/[^"\\]+\.mp4/);
                        return m ? m[0] : '';
                    }} catch(e) {{ return ''; }}
                }})()"#
            ),
        )
        .await
        .unwrap_or(serde_json::Value::Null);
        if let Some(u) = v.as_str() {
            if !u.is_empty() {
                mp4 = u.to_string();
                break;
            }
        }
        sleep(Duration::from_secs(4)).await;
    }
    if mp4.is_empty() {
        bail!("[fal] Hết giờ chờ mà chưa thấy URL video (chatId={chat_id})");
    }
    say!("[fal] URL video: {mp4}");

    say!("[fal] Đang tải video...");
    let url_js = serde_json::to_string(&mp4).unwrap();
    let b64 = eval_json(
        page,
        format!(
            r#"(async () => {{
                try {{
                    const r = await fetch({url_js});
                    const b = new Uint8Array(await r.arrayBuffer());
                    let bin=''; const c=0x8000;
                    for (let i=0;i<b.length;i+=c) bin += String.fromCharCode.apply(null, b.subarray(i,i+c));
                    return btoa(bin);
                }} catch(e) {{ return ''; }}
            }})()"#
        ),
    )
    .await
    .unwrap_or(serde_json::Value::Null);
    let b64 = b64.as_str().unwrap_or("");
    if b64.is_empty() {
        say!("[fal] Không tải được bytes, nhưng URL ở trên vẫn dùng được: {mp4}");
        return Ok(());
    }
    let bytes = b64_decode(b64);
    let file = video_out_path(cfg, chat_id);
    std::fs::write(&file, &bytes).with_context(|| format!("Không ghi được {}", file.display()))?;
    say!("[fal] ✅ Đã lưu video {} ({} KB)", file.display(), bytes.len() / 1024);
    Ok(())
}

/// Đăng nhập fal rồi tạo 1 video + BẮT request API nội bộ (/api/agent-v2/chat).
async fn fal_capture(
    browser: &Browser,
    cfg: &Config,
    stop: &mut watch::Receiver<bool>,
) -> Result<()> {
    use chromiumoxide::cdp::browser_protocol::network::{
        EnableParams, EventRequestWillBeSent, EventResponseReceived, GetRequestPostDataParams,
        GetResponseBodyParams,
    };
    use std::sync::Arc;

    fal_login(browser, cfg, stop).await?;

    // chatId do app sinh ra khi bấm gửi — bắt từ payload request thật để sau poll kết quả.
    let chat_slot: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

    // Lấy tab fal, điều hướng tới /agent.
    let mut page = None;
    for p in browser.pages().await.unwrap_or_default() {
        if url_of(&p).await.starts_with("https://fal.ai") {
            page = Some(p);
            break;
        }
    }
    let page = page.context("Không tìm thấy tab fal sau khi đăng nhập")?;
    if !url_of(&page).await.contains("/agent") {
        let _ = page.goto("https://fal.ai/agent").await;
        sleep(Duration::from_secs(6)).await;
    }

    let _ = page.execute(EnableParams::default()).await;

    fn is_fal_api(u: &str) -> bool {
        u.contains("fal.ai/api/agent-v2") || u.contains("fal.ai/api/trpc")
    }

    // Log mọi POST tới API nội bộ fal kèm payload (nhất là /api/agent-v2/chat).
    if let Ok(mut reqs) = page.event_listener::<EventRequestWillBeSent>().await {
        let page_req = page.clone();
        let chat_slot_cap = chat_slot.clone();
        tokio::spawn(async move {
            while let Some(ev) = reqs.next().await {
                let u = ev.request.url.clone();
                let m = ev.request.method.clone();
                if is_fal_api(&u) && m.eq_ignore_ascii_case("post") {
                    log_line(format!("[API REQ] {m} {u}"));
                    if let Ok(h) = serde_json::to_string(&ev.request.headers) {
                        log_line(format!("          headers: {h}"));
                    }
                    if ev.request.has_post_data == Some(true) {
                        let rid = ev.request_id.clone();
                        let p = page_req.clone();
                        let is_chat = u.contains("agent-v2/chat");
                        let slot = chat_slot_cap.clone();
                        tokio::spawn(async move {
                            for d in [150u64, 500, 1200, 2500] {
                                sleep(Duration::from_millis(d)).await;
                                if let Ok(r) =
                                    p.execute(GetRequestPostDataParams::new(rid.clone())).await
                                {
                                    let full = r.post_data.clone();
                                    let body: String = full.chars().take(3500).collect();
                                    log_line(format!("          payload: {body}"));
                                    // Trích chatId từ payload của /api/agent-v2/chat.
                                    if is_chat {
                                        if let Ok(j) =
                                            serde_json::from_str::<serde_json::Value>(&full)
                                        {
                                            if let Some(cid) =
                                                j.get("chatId").and_then(|v| v.as_str())
                                            {
                                                let mut g = slot.lock().unwrap();
                                                if g.is_none() {
                                                    *g = Some(cid.to_string());
                                                }
                                            }
                                        }
                                    }
                                    break;
                                }
                            }
                        });
                    }
                }
            }
        });
    }

    // Log response các endpoint liên quan sinh video.
    if let Ok(mut res) = page.event_listener::<EventResponseReceived>().await {
        let page_body = page.clone();
        tokio::spawn(async move {
            while let Some(ev) = res.next().await {
                let u = ev.response.url.clone();
                let lower = u.to_lowercase();
                let interesting = is_fal_api(&u)
                    && (lower.contains("agent-v2/chat")
                        || lower.contains("turns")
                        || lower.contains("generationsummary")
                        || lower.contains("getmedia")
                        || lower.contains("video"));
                if interesting {
                    log_line(format!("[API RES] {} {}", ev.response.status, u));
                    let rid = ev.request_id.clone();
                    let p = page_body.clone();
                    tokio::spawn(async move {
                        sleep(Duration::from_millis(900)).await;
                        if let Ok(b) = p.execute(GetResponseBodyParams::new(rid)).await {
                            let body: String = b.body.chars().take(1500).collect();
                            log_line(format!("          body: {body}"));
                        }
                    });
                }
            }
        });
    }

    // Chọn model (mặc định H3 Max Text to Video) trong dropdown góc phải.
    let model = cfg.fal_model.as_deref().unwrap_or(FAL_DEFAULT_MODEL);
    let msel = fal_select_model(&page, model).await;
    say!("[fal-capture] Chọn model '{model}': {msel}");
    sleep(Duration::from_millis(2500)).await;

    // Điền prompt.
    let prompt = cfg.fal_prompt.as_deref().unwrap_or(FAL_DEFAULT_PROMPT);
    say!("[fal-capture] Điền prompt: {prompt}");
    let filled = fal_fill_prompt(&page, prompt).await;
    say!("[fal-capture] Điền: {filled}");
    sleep(Duration::from_millis(3000)).await;

    say!("[fal-capture] Bấm gửi...");
    let clicked = fal_click_send(&page).await;
    say!("[fal-capture] Kết quả bấm: {clicked}");

    // Chờ bắt được chatId từ request thật (hoặc từ URL /agent/<id> sau khi app điều hướng).
    let deadline = Instant::now() + Duration::from_secs(cfg.manual_timeout_secs.max(600));
    let chat_id = fal_wait_chat_id(&page, &chat_slot, stop, 45).await?;
    say!("[fal-capture] Đã bắt chatId={chat_id}. Chờ video + tải về...");

    fal_poll_and_download(&page, &chat_id, deadline, stop, cfg).await
}

/// Đăng nhập fal rồi tạo NHIỀU video: mỗi prompt lặp `count` lần (bấm thật + tải về).
async fn fal_batch(
    browser: &Browser,
    cfg: &Config,
    prompts: &[PromptSpec],
    stop: &mut watch::Receiver<bool>,
) -> Result<()> {
    use chromiumoxide::cdp::browser_protocol::network::{
        EnableParams, EventRequestWillBeSent, GetRequestPostDataParams,
    };
    use std::sync::Arc;

    fal_login(browser, cfg, stop).await?;

    let mut page = None;
    for p in browser.pages().await.unwrap_or_default() {
        if url_of(&p).await.starts_with("https://fal.ai") {
            page = Some(p);
            break;
        }
    }
    let page = page.context("Không tìm thấy tab fal sau khi đăng nhập")?;
    let _ = page.execute(EnableParams::default()).await;

    // Listener: luôn cập nhật chatId mới nhất từ payload POST /api/agent-v2/chat.
    let chat_slot: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    if let Ok(mut reqs) = page.event_listener::<EventRequestWillBeSent>().await {
        let page_req = page.clone();
        let slot = chat_slot.clone();
        tokio::spawn(async move {
            while let Some(ev) = reqs.next().await {
                if ev.request.url.contains("agent-v2/chat")
                    && ev.request.method.eq_ignore_ascii_case("post")
                    && ev.request.has_post_data == Some(true)
                {
                    let rid = ev.request_id.clone();
                    let p = page_req.clone();
                    let slot = slot.clone();
                    tokio::spawn(async move {
                        for d in [150u64, 500, 1200, 2500] {
                            sleep(Duration::from_millis(d)).await;
                            if let Ok(r) = p.execute(GetRequestPostDataParams::new(rid.clone())).await
                            {
                                if let Ok(j) =
                                    serde_json::from_str::<serde_json::Value>(&r.post_data)
                                {
                                    if let Some(cid) = j.get("chatId").and_then(|v| v.as_str()) {
                                        *slot.lock().unwrap() = Some(cid.to_string());
                                    }
                                }
                                break;
                            }
                        }
                    });
                }
            }
        });
    }

    let total: u32 = prompts.iter().filter(|p| !p.text.trim().is_empty()).map(|p| p.count).sum();
    if total == 0 {
        bail!("Chưa có prompt nào để tạo video");
    }
    let mut made = 0u32;
    let mut ok = 0u32;
    for (pi, spec) in prompts.iter().enumerate() {
        let text = spec.text.trim();
        if text.is_empty() {
            continue;
        }
        for k in 0..spec.count {
            if *stop.borrow() {
                bail!("Đã dừng theo yêu cầu");
            }
            made += 1;
            say!(
                "[fal-batch] ({made}/{total}) prompt #{} video {}/{}: {text}",
                pi + 1,
                k + 1,
                spec.count
            );
            // Mở phiên chat mới (reset về /agent không kèm id).
            *chat_slot.lock().unwrap() = None;
            let _ = page.goto("https://fal.ai/agent").await;
            sleep(Duration::from_secs(7)).await;

            // Chọn model trước khi gõ prompt.
            let model = cfg.fal_model.as_deref().unwrap_or(FAL_DEFAULT_MODEL);
            let msel = fal_select_model(&page, model).await;
            say!("[fal-batch] Chọn model '{model}': {msel}");
            sleep(Duration::from_millis(2500)).await;

            let filled = fal_fill_prompt(&page, text).await;
            say!("[fal-batch] Điền: {filled}");
            sleep(Duration::from_millis(3000)).await;
            let clicked = fal_click_send(&page).await;
            say!("[fal-batch] Bấm: {clicked}");

            let chat_id = match fal_wait_chat_id(&page, &chat_slot, stop, 45).await {
                Ok(c) => c,
                Err(e) => {
                    say!("[fal-batch] Bỏ qua video này: {e:#}");
                    continue;
                }
            };
            let deadline = Instant::now() + Duration::from_secs(cfg.manual_timeout_secs.max(600));
            match fal_poll_and_download(&page, &chat_id, deadline, stop, cfg).await {
                Ok(()) => ok += 1,
                Err(e) => say!("[fal-batch] Video lỗi (chatId={chat_id}): {e:#}"),
            }
            // Nghỉ giữa các video cho đỡ dồn dập.
            sleep(Duration::from_secs(4)).await;
        }
    }
    say!("[fal-batch] ✅ Xong: {ok}/{total} video.");
    Ok(())
}

/// Chạy hàng loạt cho MỘT tài khoản: mở Chrome riêng, đăng nhập, tạo video theo prompts rồi đóng.
/// GUI gọi hàm này song song cho từng tài khoản (A->Z: Google -> fal.ai -> Tạo -> Tải).
pub async fn run_fal_batch(
    cfg: &Config,
    prompts: Vec<PromptSpec>,
    mut stop: watch::Receiver<bool>,
) -> Result<()> {
    cfg.validate()?;
    let session = launch_cdp(cfg).await?;
    let mut stop_work = stop.clone();
    let work = async {
        ensure_google(&session.browser, cfg, &mut stop_work).await?;
        fal_batch(&session.browser, cfg, &prompts, &mut stop_work).await
    };
    let result = tokio::select! {
        r = work => r,
        true = stopped(&mut stop) => Err(anyhow!("Đã dừng theo yêu cầu")),
    };
    match &result {
        Ok(()) => say!("[{}] Hoàn tất.", cfg.email),
        Err(e) => say!("[{}] Lỗi: {e:#}", cfg.email),
    }
    session.close().await;
    result
}

/// Đọc tỷ lệ khung hình (mặc định 9:16) và thời lượng giây (3..=30, mặc định 15 nếu prompt có 15s) từ prompt.
fn happywan_parse_prompt_params(prompt: &str) -> (&'static str, u32) {
    let aspect = if prompt.contains("16:9") {
        "16:9"
    } else if prompt.contains("3:4") {
        "3:4"
    } else if prompt.contains("4:3") {
        "4:3"
    } else if prompt.contains("1:1") {
        "1:1"
    } else {
        "9:16"
    };
    let lower = prompt.to_lowercase();
    let mut dur = 5u32;
    let bytes = lower.as_bytes();
    for (i, _) in lower.match_indices("second") {
        let prefix = lower[..i].trim_end();
        let digits: String = prefix
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        if let Ok(n) = digits.parse::<u32>() {
            if (3..=30).contains(&n) {
                dur = n;
                break;
            }
        }
    }
    if dur == 5 {
        for i in 0..bytes.len() {
            if bytes[i] == b's' && i > 0 && bytes[i - 1].is_ascii_digit() {
                let next_ok = i + 1 >= bytes.len() || !bytes[i + 1].is_ascii_alphabetic();
                if next_ok {
                    let mut j = i;
                    while j > 0 && bytes[j - 1].is_ascii_digit() {
                        j -= 1;
                    }
                    if let Ok(n) = lower[j..i].parse::<u32>() {
                        if (3..=30).contains(&n) {
                            dur = n;
                            break;
                        }
                    }
                }
            }
        }
    }
    (aspect, dur)
}

/// Tìm URL .mp4 nằm bên trong CÙNG object JSON chứa đúng `task_id` (tránh tải nhầm video mẫu/cũ).
fn find_mp4_for_task(val: &serde_json::Value, task_id: &str) -> Option<String> {
    fn first_mp4_in_value(v: &serde_json::Value) -> Option<String> {
        match v {
            serde_json::Value::String(s) => {
                if s.starts_with("http") && s.contains(".mp4") {
                    Some(s.clone())
                } else {
                    None
                }
            }
            serde_json::Value::Array(arr) => arr.iter().find_map(first_mp4_in_value),
            serde_json::Value::Object(map) => {
                for key in ["videoUrl", "outputUrl", "resultUrl", "playUrl", "url", "mp4Url"] {
                    if let Some(found) = map.get(key).and_then(first_mp4_in_value) {
                        return Some(found);
                    }
                }
                map.values().find_map(first_mp4_in_value)
            }
            _ => None,
        }
    }

    match val {
        serde_json::Value::Object(map) => {
            let matches_id = ["taskId", "id", "task_id"].iter().any(|k| {
                map.get(*k)
                    .map(|v| match v {
                        serde_json::Value::String(s) => s == task_id,
                        serde_json::Value::Number(n) => n.to_string() == task_id,
                        _ => false,
                    })
                    .unwrap_or(false)
            });
            if matches_id {
                if let Some(mp4) = first_mp4_in_value(val) {
                    return Some(mp4);
                }
            }
            map.values().find_map(|v| find_mp4_for_task(v, task_id))
        }
        serde_json::Value::Array(arr) => arr.iter().find_map(|v| find_mp4_for_task(v, task_id)),
        _ => None,
    }
}

/// Tìm script inpaint_logo.py cạnh file exe hoặc ở thư mục hiện tại.
fn find_inpaint_script() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("inpaint_logo.py"));
            if let Some(p2) = dir.parent().and_then(|p| p.parent()) {
                candidates.push(p2.join("inpaint_logo.py"));
            }
        }
    }
    candidates.push(PathBuf::from("inpaint_logo.py"));
    candidates.into_iter().find(|p| p.exists())
}

/// Gọi inpaint_logo.py xóa watermark HappyWan ở góc dưới phải; trả về true nếu xóa thành công.
fn happywan_remove_logo(raw_path: &Path, out_path: &Path) -> Result<()> {
    let script = find_inpaint_script()
        .context("Không tìm thấy inpaint_logo.py để xóa logo HappyWan")?;
    let mut cmd = std::process::Command::new("python");
    cmd.arg(&script)
        .arg(raw_path)
        .arg(out_path)
        .arg("--pct")
        .arg("12");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let output = cmd.output().context("Không chạy được python inpaint_logo.py")?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        bail!("inpaint_logo.py lỗi: {err}");
    }
    let sz = std::fs::metadata(out_path).map(|m| m.len()).unwrap_or(0);
    if sz == 0 {
        bail!("File sau khi xóa logo bị rỗng");
    }
    Ok(())
}

/// Tạo video hàng loạt trên HappyWan: chọn Wan 3.0 / 480P / tỷ lệ & số giây theo prompt,
/// bắt đúng taskId từ POST /api/v2/tasks, poll đúng taskId rồi tải về + xóa logo HappyWan.
async fn happywan_batch(
    browser: &Browser,
    cfg: &Config,
    prompts: &[PromptSpec],
    stop: &mut watch::Receiver<bool>,
) -> Result<()> {
    use chromiumoxide::cdp::browser_protocol::network::{EnableParams, EventResponseReceived, GetResponseBodyParams};
    use std::collections::HashMap;
    use std::sync::Arc;

    happywan_login(browser, cfg, stop).await?;

    let mut page = None;
    for p in browser.pages().await.unwrap_or_default() {
        if url_of(&p).await.contains("happywan.com") {
            page = Some(p);
            break;
        }
    }
    let page = page.context("Không tìm thấy tab happywan sau khi đăng nhập")?;
    let _ = page.execute(EnableParams::default()).await;

    let created_task: Arc<Mutex<Option<Result<String, String>>>> = Arc::new(Mutex::new(None));
    let task_mp4s: Arc<Mutex<HashMap<String, String>>> = Arc::new(Mutex::new(HashMap::new()));
    let active_task_id: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

    if let Ok(mut res) = page.event_listener::<EventResponseReceived>().await {
        let p_body = page.clone();
        let created_slot = created_task.clone();
        let mp4_map = task_mp4s.clone();
        let active_slot = active_task_id.clone();
        tokio::spawn(async move {
            while let Some(ev) = res.next().await {
                let u = ev.response.url.clone();
                if !u.contains("aorizon.com/api") && !u.contains("gw.happyhorse.com/api") {
                    continue;
                }
                let is_create = u.contains("aorizon.com/api/v2/tasks") && !u.contains("/price");
                let is_poll = u.contains("/tasks") || u.contains("/session") || u.contains("/work");
                if !is_create && !is_poll {
                    continue;
                }
                let rid = ev.request_id.clone();
                let p = p_body.clone();
                let created_slot = created_slot.clone();
                let mp4_map = mp4_map.clone();
                let active_slot = active_slot.clone();
                tokio::spawn(async move {
                    sleep(Duration::from_millis(500)).await;
                    if let Ok(b) = p.execute(GetResponseBodyParams::new(rid)).await {
                        let body = &b.body;
                        if is_create && (body.contains("RGV587") || body.contains("_____tmd_____")) {
                            *created_slot.lock().unwrap() = Some(Err("CAPTCHA_SLIDER".to_string()));
                            return;
                        }
                        if let Ok(json) = serde_json::from_str::<serde_json::Value>(body) {
                            if is_create {
                                let tid = json.get("data").and_then(|d| {
                                    let val = d.get("taskId").or_else(|| d.get("id")).unwrap_or(d);
                                    match val {
                                        serde_json::Value::String(s) => Some(s.clone()),
                                        serde_json::Value::Number(n) => Some(n.to_string()),
                                        _ => None,
                                    }
                                });
                                if let Some(id) = tid {
                                    let mut g = created_slot.lock().unwrap();
                                    if g.is_none() {
                                        *g = Some(Ok(id));
                                    }
                                }
                            }
                            if let Some(target_id) = active_slot.lock().unwrap().clone() {
                                if let Some(mp4) = find_mp4_for_task(&json, &target_id) {
                                    mp4_map.lock().unwrap().insert(target_id, mp4);
                                }
                            }
                        }
                    }
                });
            }
        });
    }

    let total: u32 = prompts.iter().filter(|p| !p.text.trim().is_empty()).map(|p| p.count).sum();
    if total == 0 {
        bail!("Chưa có prompt nào để tạo video");
    }

    let mut made = 0u32;
    let mut ok_cnt = 0u32;
    for (pi, spec) in prompts.iter().enumerate() {
        let text = spec.text.trim();
        if text.is_empty() {
            continue;
        }
        let (aspect, dur) = happywan_parse_prompt_params(text);
        for k in 0..spec.count {
            if *stop.borrow() {
                bail!("Đã dừng theo yêu cầu");
            }
            made += 1;
            say!(
                "[happywan-batch] ({made}/{total}) prompt #{} video {}/{} (Wan 3.0 · 480P · {aspect} · {dur}s)",
                pi + 1,
                k + 1,
                spec.count
            );

            *created_task.lock().unwrap() = None;
            *active_task_id.lock().unwrap() = None;

            let _ = page.goto(HAPPYWAN_URL).await;
            sleep(Duration::from_secs(6)).await;

            let aspect_js = serde_json::to_string(aspect).unwrap();
            let dur_js = serde_json::to_string(&dur.to_string()).unwrap();
            let prompt_js = serde_json::to_string(text).unwrap();

            // 1) Chọn Model Wan 3.0
            let _ = page
                .evaluate_expression(
                    r#"(() => {
                        const b = document.querySelector('button[aria-label="Select model version"]');
                        if (b) b.click();
                    })()"#,
                )
                .await;
            sleep(Duration::from_millis(600)).await;
            let _ = page
                .evaluate_expression(
                    r#"(() => {
                        const pop = document.querySelector('[data-radix-popper-content-wrapper], [role="menu"], [role="listbox"]');
                        if (!pop) return;
                        const items = [...pop.querySelectorAll('button, [role="menuitem"], [role="option"], div')];
                        const target = items.find(el => (el.innerText || '').includes('3.0'));
                        if (target) target.click();
                    })()"#,
                )
                .await;
            sleep(Duration::from_millis(600)).await;

            // 2) Chọn 480P + aspect ratio
            let _ = page
                .evaluate_expression(
                    r#"(() => {
                        const b = document.querySelector('button[aria-label="Select generation settings"]');
                        if (b) b.click();
                    })()"#,
                )
                .await;
            sleep(Duration::from_millis(600)).await;
            let _ = page
                .evaluate_expression(format!(
                    r#"(() => {{
                        const els = [...document.querySelectorAll('*')].filter(e => e.offsetParent && e.children.length === 0);
                        const p480 = els.find(e => (e.innerText || '').trim() === '480P');
                        if (p480) p480.click();
                        const asp = els.find(e => (e.innerText || '').trim() === {aspect_js});
                        if (asp) asp.click();
                        document.dispatchEvent(new KeyboardEvent('keydown', {{ key: 'Escape', bubbles: true }}));
                    }})()"#
                ))
                .await;
            sleep(Duration::from_millis(500)).await;

            // 3) Chọn thời lượng
            let _ = page
                .evaluate_expression(
                    r#"(() => {
                        const b = document.querySelector('button[aria-label="Select video duration"]');
                        if (b) b.click();
                    })()"#,
                )
                .await;
            sleep(Duration::from_millis(600)).await;
            let _ = page
                .evaluate_expression(format!(
                    r#"(() => {{
                        const pop = document.querySelector('[data-radix-popper-content-wrapper], [role="menu"], [role="listbox"]');
                        if (pop) {{
                            const inp = pop.querySelector('input[type="number"], input');
                            if (inp) {{
                                inp.focus();
                                const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
                                setter.call(inp, {dur_js});
                                inp.dispatchEvent(new Event('input', {{ bubbles: true }}));
                                inp.dispatchEvent(new Event('change', {{ bubbles: true }}));
                                inp.dispatchEvent(new KeyboardEvent('keydown', {{ key: 'Enter', bubbles: true }}));
                            }}
                        }}
                        document.dispatchEvent(new KeyboardEvent('keydown', {{ key: 'Escape', bubbles: true }}));
                    }})()"#
                ))
                .await;
            sleep(Duration::from_millis(500)).await;

            // 4) Điền prompt (React native setter)
            let filled = page
                .evaluate_expression(format!(
                    r#"(() => {{
                        const ed = document.querySelector('textarea');
                        if (!ed) return 'no-editor';
                        ed.focus();
                        const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set;
                        setter.call(ed, {prompt_js});
                        ed.dispatchEvent(new Event('input', {{ bubbles: true }}));
                        ed.dispatchEvent(new Event('change', {{ bubbles: true }}));
                        return 'filled:' + ed.value.length;
                    }})()"#
                ))
                .await
                .ok()
                .and_then(|v| v.into_value::<String>().ok())
                .unwrap_or_default();
            say!("[happywan-batch] Điền prompt: {filled}");
            sleep(Duration::from_millis(1200)).await;

            // 5) Bấm nút Generate video
            let clicked = page
                .evaluate_expression(
                    r#"(() => {
                        const b = document.querySelector('button[aria-label^="Generate video"]');
                        if (!b) return 'no-generate-btn';
                        if (b.disabled) return 'disabled:' + (b.getAttribute('aria-label') || '');
                        b.click();
                        return 'clicked:' + (b.getAttribute('aria-label') || '');
                    })()"#,
                )
                .await
                .ok()
                .and_then(|v| v.into_value::<String>().ok())
                .unwrap_or_default();
            say!("[happywan-batch] Bấm tạo: {clicked}");

            // 6) Chờ bắt chính xác taskId từ POST /api/v2/tasks
            let tid_deadline = Instant::now() + Duration::from_secs(35);
            let mut task_id = String::new();
            while Instant::now() < tid_deadline {
                if *stop.borrow() {
                    bail!("Đã dừng theo yêu cầu");
                }
                if let Some(res) = created_task.lock().unwrap().take() {
                    match res {
                        Ok(id) => {
                            task_id = id;
                            break;
                        }
                        Err(e) if e == "CAPTCHA_SLIDER" => {
                            say!(">>> [happywan-batch] Dính CAPTCHA trượt Alibaba. Hãy kéo CAPTCHA ngay trên cửa sổ Chrome!");
                        }
                        Err(e) => {
                            say!("[happywan-batch] Lỗi tạo task: {e}");
                            break;
                        }
                    }
                }
                sleep(Duration::from_millis(500)).await;
            }

            if task_id.is_empty() {
                say!("[happywan-batch] Không bắt được taskId cho video này (có thể thiếu credit hoặc lỗi), bỏ qua.");
                continue;
            }

            *active_task_id.lock().unwrap() = Some(task_id.clone());
            say!("[happywan-batch] Đã bắt được taskId={task_id}. Đang chờ đúng taskId này render xong...");

            // 7) Chờ đúng taskId render xong (poll API theo taskId, KHÔNG quét <video> trên DOM)
            let poll_deadline = Instant::now() + Duration::from_secs(cfg.manual_timeout_secs.max(600));
            let mut mp4_url = String::new();
            let tid_js = serde_json::to_string(&task_id).unwrap();
            while Instant::now() < poll_deadline {
                if *stop.borrow() {
                    bail!("Đã dừng theo yêu cầu");
                }
                if let Some(u) = task_mp4s.lock().unwrap().get(&task_id).cloned() {
                    mp4_url = u;
                    break;
                }
                // Chủ động query API task detail theo taskId trong context trình duyệt
                let fetched = eval_json(
                    &page,
                    format!(
                        r#"(async () => {{
                            try {{
                                const r = await fetch('https://api-gateway.aorizon.com/api/v2/tasks/' + encodeURIComponent({tid_js}), {{credentials:'include'}});
                                if (!r.ok) return null;
                                return await r.json();
                            }} catch(e) {{ return null; }}
                        }})()"#
                    ),
                )
                .await;
                if let Ok(json) = fetched {
                    if let Some(u) = find_mp4_for_task(&json, &task_id) {
                        mp4_url = u;
                        break;
                    }
                }
                sleep(Duration::from_secs(4)).await;
            }

            if mp4_url.is_empty() {
                say!("[happywan-batch] Hết giờ chờ mà chưa thấy URL cho taskId={task_id}");
                continue;
            }

            say!("[happywan-batch] URL đúng taskId={task_id}: {mp4_url}");
            let out_path = video_out_path(cfg, &task_id);
            let raw_path = out_path.with_extension("raw.mp4");

            let bytes = reqwest::get(&mp4_url)
                .await
                .context("Không tải được file mp4 từ HappyWan")?
                .bytes()
                .await
                .context("Lỗi đọc bytes mp4")?;
            std::fs::write(&raw_path, &bytes)
                .with_context(|| format!("Không ghi được {}", raw_path.display()))?;
            say!(
                "[happywan-batch] Đã tải bản gốc ({} KB), đang xóa logo HappyWan...",
                bytes.len() / 1024
            );

            match happywan_remove_logo(&raw_path, &out_path) {
                Ok(()) => {
                    let _ = std::fs::remove_file(&raw_path);
                    let final_kb = std::fs::metadata(&out_path).map(|m| m.len() / 1024).unwrap_or(0);
                    say!("[happywan-batch] ✅ Đã lưu video KHÔNG LOGO: {} ({final_kb} KB)", out_path.display());
                    ok_cnt += 1;
                }
                Err(e) => {
                    let _ = std::fs::rename(&raw_path, &out_path);
                    say!("[happywan-batch] ⚠️ Xóa logo lỗi ({e:#}), đã giữ bản gốc tại {}", out_path.display());
                    ok_cnt += 1;
                }
            }
            sleep(Duration::from_secs(3)).await;
        }
    }

    say!("[happywan-batch] ✅ Hoàn tất: {ok_cnt}/{total} video.");
    Ok(())
}

#[derive(Clone, Debug, Deserialize)]
pub struct MailProduct {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub price: serde_json::Value,
    #[serde(default)]
    pub amount: i64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct MailCheckResult {
    pub ok: bool,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub money_raw: String,
    #[serde(default)]
    pub products: Vec<MailProduct>,
    #[serde(default)]
    pub error: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct MailBuyResult {
    pub ok: bool,
    #[serde(default)]
    pub lines: Vec<String>,
    #[serde(default)]
    pub msg: String,
    #[serde(default)]
    pub money_raw: String,
    #[serde(default)]
    pub error: String,
}

fn find_mail_shop_cli() -> Result<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("mail_shop_cli.py"));
            if let Some(p2) = dir.parent().and_then(|p| p.parent()) {
                candidates.push(p2.join("mail_shop_cli.py"));
            }
        }
    }
    candidates.push(PathBuf::from("mail_shop_cli.py"));
    candidates
        .into_iter()
        .find(|p| p.exists())
        .context("Không tìm thấy mail_shop_cli.py")
}

fn run_mail_shop_cli(args: &[&str]) -> Result<String> {
    let script = find_mail_shop_cli()?;
    let mut cmd = std::process::Command::new("python");
    cmd.arg(&script).args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let out = cmd.output().context("Không chạy được python mail_shop_cli.py")?;
    let txt = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if txt.is_empty() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        bail!("mail_shop_cli.py không trả dữ liệu: {err}");
    }
    Ok(txt)
}

/// Kiểm tra số dư và danh sách gói mail từ gmailvip.vn / 1trieumail.com.
pub fn mail_shop_check(provider: &str, api_key: &str) -> Result<MailCheckResult> {
    let raw = run_mail_shop_cli(&["check", "--provider", provider, "--key", api_key])?;
    let res: MailCheckResult = serde_json::from_str(&raw).context("Lỗi parse JSON mail_shop_check")?;
    if !res.ok {
        bail!("{}", if res.error.is_empty() { "Lỗi kiểm tra API mail" } else { &res.error });
    }
    Ok(res)
}

/// Mua gói mail qua API và trả về danh sách `email|password`.
pub fn mail_shop_buy(provider: &str, api_key: &str, product_id: &str, amount: u32) -> Result<MailBuyResult> {
    let amt = amount.to_string();
    let raw = run_mail_shop_cli(&[
        "buy",
        "--provider",
        provider,
        "--key",
        api_key,
        "--product",
        product_id,
        "--amount",
        &amt,
    ])?;
    let res: MailBuyResult = serde_json::from_str(&raw).context("Lỗi parse JSON mail_shop_buy")?;
    if !res.ok {
        bail!("{}", if res.error.is_empty() { "Lỗi mua mail API" } else { &res.error });
    }
    Ok(res)
}

/// Chạy hàng loạt HappyWan cho MỘT tài khoản (A->Z: Google -> HappyWan -> Tạo -> Tải đúng taskId -> Xóa logo).
pub async fn run_happywan_batch(
    cfg: &Config,
    prompts: Vec<PromptSpec>,
    mut stop: watch::Receiver<bool>,
) -> Result<()> {
    cfg.validate()?;
    let session = launch_cdp(cfg).await?;
    let mut stop_work = stop.clone();
    let work = async {
        ensure_google(&session.browser, cfg, &mut stop_work).await?;
        happywan_batch(&session.browser, cfg, &prompts, &mut stop_work).await
    };
    let result = tokio::select! {
        r = work => r,
        true = stopped(&mut stop) => Err(anyhow!("Đã dừng theo yêu cầu")),
    };
    match &result {
        Ok(()) => say!("[{}] Hoàn tất HappyWan.", cfg.email),
        Err(e) => say!("[{}] Lỗi HappyWan: {e:#}", cfg.email),
    }
    session.close().await;
    result
}

/// Chạy trọn gói CẢ 2 WEB (Google -> fal.ai -> HappyWan) cho MỘT tài khoản trên cùng 1 phiên Chrome.
pub async fn run_both_batch(
    cfg: &Config,
    prompts: Vec<PromptSpec>,
    mut stop: watch::Receiver<bool>,
) -> Result<()> {
    cfg.validate()?;
    let session = launch_cdp(cfg).await?;
    let mut stop_work = stop.clone();
    let work = async {
        ensure_google(&session.browser, cfg, &mut stop_work).await?;
        if let Err(e) = fal_batch(&session.browser, cfg, &prompts, &mut stop_work).await {
            if *stop_work.borrow() {
                return Err(e);
            }
            say!("[{}] Lỗi fal.ai (vẫn chạy tiếp HappyWan): {e:#}", cfg.email);
        }
        happywan_batch(&session.browser, cfg, &prompts, &mut stop_work).await
    };
    let result = tokio::select! {
        r = work => r,
        true = stopped(&mut stop) => Err(anyhow!("Đã dừng theo yêu cầu")),
    };
    match &result {
        Ok(()) => say!("[{}] Hoàn tất CẢ 2 WEB (fal.ai + HappyWan).", cfg.email),
        Err(e) => say!("[{}] Lỗi chạy 2 web: {e:#}", cfg.email),
    }
    session.close().await;
    result
}

/// Gọi API nội bộ fal THẲNG (in-page fetch) để tạo video rồi tự tải về — không bấm UI.
async fn fal_api(browser: &Browser, cfg: &Config, stop: &mut watch::Receiver<bool>) -> Result<()> {
    use chromiumoxide::cdp::browser_protocol::network::{EnableParams, EventRequestWillBeSent};
    use std::sync::Arc;

    fal_login(browser, cfg, stop).await?;

    let mut page = None;
    for p in browser.pages().await.unwrap_or_default() {
        if url_of(&p).await.starts_with("https://fal.ai") {
            page = Some(p);
            break;
        }
    }
    let page = page.context("Không tìm thấy tab fal sau khi đăng nhập")?;

    // Bắt header (nhất là CSRF) từ một POST thật của app khi tải /agent.
    let _ = page.execute(EnableParams::default()).await;
    let hdrs = Arc::new(Mutex::new(None::<serde_json::Value>));
    if let Ok(mut reqs) = page.event_listener::<EventRequestWillBeSent>().await {
        let hdrs2 = hdrs.clone();
        tokio::spawn(async move {
            while let Some(ev) = reqs.next().await {
                if ev.request.url.contains("fal.ai/api/")
                    && ev.request.method.eq_ignore_ascii_case("post")
                {
                    if let Ok(h) = serde_json::to_value(&ev.request.headers) {
                        let mut g = hdrs2.lock().unwrap();
                        if g.is_none() {
                            *g = Some(h);
                        }
                    }
                }
            }
        });
    }
    say!("[fal-api] Nạp /agent để bắt header CSRF...");
    let _ = page.goto("https://fal.ai/agent").await;
    sleep(Duration::from_secs(8)).await;

    // Trích cookie để có thể gọi API không cần Chrome lần sau.
    if let Ok(ck) = harvest_fal_cookies(&page).await {
        if !ck.is_empty() {
            if let Ok(f) = cfg.profile_path().map(|p| p.join("fal_cookies.txt")) {
                let _ = std::fs::write(&f, &ck);
                say!(
                    "[fal-api] Lưu cookie ({} mục) cho chế độ không-Chrome: {}",
                    ck.matches('=').count(),
                    f.display()
                );
            }
        }
    }

    // Lọc các header liên quan CSRF/phiên để gắn vào fetch.
    let mut extra = serde_json::Map::new();
    if let Some(serde_json::Value::Object(map)) = hdrs.lock().unwrap().clone() {
        for (k, v) in map {
            let kl = k.to_lowercase();
            if kl.contains("csrf") || kl.contains("xsrf") || kl.starts_with("x-fal") {
                extra.insert(k, v);
            }
        }
    }
    say!(
        "[fal-api] Header CSRF bắt được: {}",
        if extra.is_empty() {
            "(không có — thử không cần)".to_string()
        } else {
            extra.keys().cloned().collect::<Vec<_>>().join(", ")
        }
    );
    let extra_js = serde_json::to_string(&serde_json::Value::Object(extra)).unwrap();

    let prompt = cfg.fal_prompt.as_deref().unwrap_or(FAL_DEFAULT_PROMPT);
    let prompt_js = serde_json::to_string(prompt).unwrap();
    say!("[fal-api] Gọi POST /api/agent-v2/chat ...");

    // 1) Gửi yêu cầu tạo (in-page fetch → cookie httpOnly tự gắn).
    let create = eval_json(
        &page,
        format!(
            r#"(async () => {{
                const rid = n => Array.from({{length:n}}, () => '0123456789abcdefghijklmnopqrstuv'[Math.floor(Math.random()*32)]).join('');
                const chatId = rid(20), turnId = rid(20);
                const gs = {{version:1,revision:0,groups:{{}},preferences:{{}},preferredModels:{{}},defaults:{{preferences:{{}},preferredModels:{{}}}},reviewBeforeGenerating:false}};
                const body = {{generationSettings:gs, generationSettingsOverrides:{{groups:{{}}}}, initialGenerationSettings:gs, chatId, experience:"agent", turnId, qlane:"user", messages:[{{role:"user", content:{prompt_js}}}]}};
                const headers = Object.assign({{'content-type':'application/json','accept':'*/*'}}, {extra_js});
                let status=0, errtext='';
                try {{
                    const r = await fetch('/api/agent-v2/chat', {{method:'POST', credentials:'include', headers, body: JSON.stringify(body)}});
                    status = r.status;
                    if (status >= 400) errtext = (await r.text()).slice(0,300);
                }} catch(e) {{ errtext = String(e); }}
                return JSON.stringify({{status, chatId, turnId, errtext}});
            }})()"#
        ),
    )
    .await?;
    let create: serde_json::Value =
        serde_json::from_str(create.as_str().unwrap_or("{}")).unwrap_or(serde_json::Value::Null);
    let status = create.get("status").and_then(|v| v.as_i64()).unwrap_or(0);
    let chat_id = create
        .get("chatId")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    say!("[fal-api] Kết quả tạo: status={status} chatId={chat_id}");
    if !(200..300).contains(&status) {
        let err = create.get("errtext").and_then(|v| v.as_str()).unwrap_or("");
        bail!("[fal-api] POST /api/agent-v2/chat thất bại (status={status}): {err}");
    }
    say!("[fal-api] Đã gửi. Đang chờ video sinh xong (poll getMediaPage)...");

    let deadline = Instant::now() + Duration::from_secs(cfg.manual_timeout_secs.max(600));
    fal_poll_and_download(&page, &chat_id, deadline, stop, cfg).await
}

/// Mở Chrome, đăng nhập fal, trích cookie lưu file rồi đóng — để sau chạy không-Chrome.
async fn fal_cookies(browser: &Browser, cfg: &Config, stop: &mut watch::Receiver<bool>) -> Result<()> {
    use chromiumoxide::cdp::browser_protocol::network::EnableParams;
    fal_login(browser, cfg, stop).await?;
    let mut page = None;
    for p in browser.pages().await.unwrap_or_default() {
        if url_of(&p).await.starts_with("https://fal.ai") {
            page = Some(p);
            break;
        }
    }
    let page = page.context("Không tìm thấy tab fal")?;
    if !url_of(&page).await.contains("/agent") {
        let _ = page.goto("https://fal.ai/agent").await;
        sleep(Duration::from_secs(5)).await;
    }
    let _ = page.execute(EnableParams::default()).await;
    let ck = harvest_fal_cookies(&page).await?;
    if ck.is_empty() {
        bail!("[fal-cookies] Không trích được cookie fal (đăng nhập chưa xong?)");
    }
    let f = cfg.profile_path()?.join("fal_cookies.txt");
    std::fs::write(&f, &ck).with_context(|| format!("Không ghi được {}", f.display()))?;
    say!(
        "[fal-cookies] ✅ Đã lưu {} cookie vào {}. Giờ có thể chạy `fal-api-nochrome` (không mở Chrome).",
        ck.matches('=').count(),
        f.display()
    );
    Ok(())
}

/// Gọi API nội bộ fal bằng HTTP thuần (KHÔNG mở Chrome), dùng cookie đã lưu.
async fn fal_api_nochrome(cfg: &Config, stop: &mut watch::Receiver<bool>) -> Result<()> {
    let cookie_file = cfg.profile_path()?.join("fal_cookies.txt");
    let cookie = std::fs::read_to_string(&cookie_file).with_context(|| {
        format!(
            "Chưa có cookie {}. Chạy `fal-cookies` (mở Chrome đăng nhập) một lần trước.",
            cookie_file.display()
        )
    })?;
    let cookie = cookie.trim().to_string();
    if cookie.is_empty() {
        bail!("File cookie rỗng — chạy lại `fal-cookies`.");
    }

    let client = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .build()?;

    let chat_id = rand_xid();
    let turn_id = rand_xid();
    let prompt = cfg.fal_prompt.as_deref().unwrap_or(FAL_DEFAULT_PROMPT);
    let gs = serde_json::json!({
        "version":1,"revision":0,"groups":{},"preferences":{},"preferredModels":{},
        "defaults":{"preferences":{},"preferredModels":{}},"reviewBeforeGenerating":false
    });
    let body = serde_json::json!({
        "generationSettings": gs,
        "generationSettingsOverrides": {"groups":{}},
        "initialGenerationSettings": gs,
        "chatId": chat_id,
        "experience": "agent",
        "turnId": turn_id,
        "qlane": "user",
        "messages": [{"role":"user","content": prompt}]
    });

    say!("[fal-nochrome] POST /api/agent-v2/chat (chatId={chat_id}) — KHÔNG mở Chrome...");
    let resp = client
        .post("https://fal.ai/api/agent-v2/chat")
        .header("cookie", &cookie)
        .header("content-type", "application/json")
        .header("accept", "*/*")
        .header("origin", "https://fal.ai")
        .header("referer", "https://fal.ai/agent")
        .json(&body)
        .send()
        .await
        .context("Gửi request thất bại (mạng?)")?;
    let status = resp.status();
    if !status.is_success() {
        let t = resp.text().await.unwrap_or_default();
        bail!(
            "[fal-nochrome] Tạo thất bại {status}: {} (cookie có thể đã hết hạn → chạy lại `fal-cookies`)",
            t.chars().take(300).collect::<String>()
        );
    }
    say!("[fal-nochrome] status={} — chờ video sinh...", status.as_u16());

    // Poll getMediaPage.
    let input = serde_json::json!({"0":{"json":{"chatId": chat_id, "limit": 48}}}).to_string();
    let deadline = Instant::now() + Duration::from_secs(600);
    let mut mp4 = String::new();
    while Instant::now() < deadline {
        if *stop.borrow() {
            bail!("Đã dừng theo yêu cầu");
        }
        if let Ok(r) = client
            .get("https://fal.ai/api/trpc/chat.getMediaPage")
            .query(&[("batch", "1"), ("input", input.as_str())])
            .header("cookie", &cookie)
            .header("accept", "*/*")
            .send()
            .await
        {
            if let Ok(t) = r.text().await {
                if let Some(m) = find_mp4(&t) {
                    mp4 = m;
                    break;
                }
            }
        }
        sleep(Duration::from_secs(4)).await;
    }
    if mp4.is_empty() {
        bail!("[fal-nochrome] Hết giờ chưa thấy URL video (chatId={chat_id})");
    }
    say!("[fal-nochrome] URL video: {mp4}");

    // Tải mp4.
    say!("[fal-nochrome] Đang tải video...");
    let bytes = client
        .get(&mp4)
        .send()
        .await
        .context("Tải mp4 thất bại")?
        .bytes()
        .await
        .context("Đọc bytes mp4 thất bại")?;
    let file = video_out_path(cfg, &chat_id);
    std::fs::write(&file, &bytes).with_context(|| format!("Không ghi được {}", file.display()))?;
    say!(
        "[fal-nochrome] ✅ Đã lưu video {} ({} KB) — không hề mở Chrome.",
        file.display(),
        bytes.len() / 1024
    );
    Ok(())
}

// ---------------------------------------------------------------- job

/// Mở Chrome thường (không CDP) với profile của tool, để người dùng tự dùng.
/// Mở Chrome SẠCH (không CDP, không stealth, không auto-click) với profile của 1 tài khoản,
/// trỏ tới `url`. `email` trống = dùng profile hiện tại của cfg. Dùng cho GUI "Mở tab Chrome acc".
pub fn open_chrome_clean(base: &Config, email: &str, url: &str) -> Result<()> {
    let cfg = if email.trim().is_empty() {
        base.clone()
    } else {
        base.for_account(email.trim(), "")
    };
    let chrome = cfg
        .chrome()
        .context("Không tìm thấy chrome.exe, hãy đặt chrome_path trong config")?;
    let profile = cfg.profile_path()?;
    let target = if url.trim().is_empty() {
        "https://fal.ai/login"
    } else {
        url.trim()
    };
    say!("Mở Chrome sạch [{}] tại {}", cfg.email, target);
    std::process::Command::new(chrome)
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg("--window-position=100,80")
        .arg("--window-size=1280,860")
        .arg("--no-first-run")
        .arg("--no-default-browser-check")
        .arg(target)
        .spawn()
        .context("Không mở được Chrome (profile có đang mở ở cửa sổ khác?)")?;
    Ok(())
}

fn open_plain(cfg: &Config) -> Result<()> {
    let chrome = cfg
        .chrome()
        .context("Không tìm thấy chrome.exe, hãy đặt chrome_path trong config")?;
    let profile = cfg.profile_path()?;
    say!("Mở Chrome với profile {}", profile.display());
    std::process::Command::new(chrome)
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg("--no-first-run")
        .arg("--no-default-browser-check")
        .arg(WAVESPEED_URL)
        .spawn()
        .context("Không mở được Chrome")?;
    Ok(())
}

/// Chờ tới khi `stop` thành `true` (false nếu bên gửi đã bị huỷ).
async fn stopped(stop: &mut watch::Receiver<bool>) -> bool {
    stop.wait_for(|v| *v).await.is_ok()
}

/// Chạy một job. `stop` chuyển sang `true` để dừng giữa chừng hoặc đóng trình duyệt.
/// `on_keep_open` được gọi khi job xong và trình duyệt được giữ mở cho người dùng.
pub async fn run_job(
    cfg: &Config,
    job: Job,
    mut stop: watch::Receiver<bool>,
    on_keep_open: impl FnOnce() + Send,
) -> Result<()> {
    if job == Job::Open {
        return open_plain(cfg);
    }
    if job == Job::FalApiNoChrome {
        // Không mở Chrome: gọi API bằng HTTP thuần với cookie đã lưu.
        let mut s = stop.clone();
        let result = fal_api_nochrome(cfg, &mut s).await;
        match &result {
            Ok(()) => say!("Hoàn tất."),
            Err(e) => say!("Lỗi: {e:#}"),
        }
        return result;
    }
    cfg.validate()?;

    // Một phiên Chrome thật (CDP) dùng cho cả bước Google lẫn WaveSpeed.
    let mut session = launch_cdp(cfg).await?;
    let mut was_stopped = false;

    let mut stop_work = stop.clone();
    let work = async {
        if matches!(job, Job::Google | Job::Run) {
            ensure_google(&session.browser, cfg, &mut stop_work).await?;
            if job == Job::Google {
                return Ok(());
            }
        }
        match job {
            Job::Happywan => happywan_login(&session.browser, cfg, &mut stop_work).await,
            Job::Capture => happywan_capture(&session.browser, cfg, &mut stop_work).await,
            Job::HappywanInspect => happywan_inspect(&session.browser, cfg, &mut stop_work).await,
            Job::Fal => fal_login(&session.browser, cfg, &mut stop_work).await,
            Job::FalCapture => fal_capture(&session.browser, cfg, &mut stop_work).await,
            Job::FalApi => fal_api(&session.browser, cfg, &mut stop_work).await,
            Job::FalCookies => fal_cookies(&session.browser, cfg, &mut stop_work).await,
            Job::FalInspect => fal_inspect(&session.browser, cfg, &mut stop_work).await,
            _ => wavespeed_login(&session.browser, cfg, &mut stop_work).await,
        }
    };
    let result = tokio::select! {
        r = work => r,
        true = stopped(&mut stop) => { was_stopped = true; Err(anyhow!("Đã dừng theo yêu cầu")) }
    };

    match &result {
        Ok(()) => say!("Hoàn tất."),
        Err(e) => say!("Lỗi: {e:#}"),
    }

    // Job::Google: đã lưu phiên vào profile, đóng luôn. Các job khác: giữ mở để dùng.
    if was_stopped
        || result.is_err()
        || job == Job::Google
        || job == Job::FalCookies
        || job == Job::FalInspect
        || job == Job::HappywanInspect
    {
        session.close().await;
        return result;
    }

    say!("Trình duyệt vẫn mở để bạn dùng. Đóng cửa sổ Chrome hoặc bấm Đóng trình duyệt / Enter để kết thúc.");
    on_keep_open();
    tokio::select! {
        true = stopped(&mut stop) => session.close().await,
        _ = &mut session.handler => { let _ = session.child.kill().await; }
    }
    say!("Đã đóng trình duyệt.");
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    // Body thật (rút gọn) từ gw.happyhorse.com/api/task/{id} lúc SUCCEEDED có tansferVideosUrls.
    const HW_DONE: &str = r#"{"errorCode":null,"errorMsg":null,"data":{"taskId":908862624,"status":"SUCCEEDED","progress":100,"resultVideoUrl":null,"resultVideoMediaId":null,"duration":null,"concurrentResults":[{"slotIndex":0,"status":"SUCCEEDED","resultVideoMediaId":918920278,"resultVideoUrl":"https://cdn.aorizon.cn/model-gen-video/aaa-bbb/output.mp4?auth_key=1797866646-388fb5-0-ebc4","tansferVideosUrls":{"480p_h264":"https://cdn.aorizon.cn/output/480p_h264/aaa-bbb/output/video.mp4?v=2","720p_h264":"https://cdn.aorizon.cn/output/720p_h264/aaa-bbb/output/video.mp4?v=2"},"resultCoverUrl":"https://cdn.aorizon.cn/covers/x.jpg?v=2","durationMs":5042}]},"success":true}"#;

    // Body lúc vừa SUCCEEDED, CHƯA có transcode (chỉ link ký).
    const HW_DONE_SIGNED_ONLY: &str = r#"{"data":{"taskId":908862624,"status":"SUCCEEDED","resultVideoUrl":null,"concurrentResults":[{"status":"SUCCEEDED","resultVideoUrl":"https://cdn.aorizon.cn/model-gen-video/aaa-bbb/output.mp4?auth_key=1797866644-11f55f-0-3a3c","tansferVideosUrls":{}}]},"success":true}"#;

    // Body lúc còn chạy.
    const HW_RUNNING: &str = r#"{"data":{"taskId":908862624,"status":"RUNNING","progress":42,"concurrentResults":[{"status":"RUNNING"}]},"success":true}"#;

    #[test]
    fn hw_prefers_durable_720p() {
        let (url, durable) = find_hw_mp4(HW_DONE).expect("phải bắt được URL");
        assert!(durable, "phải là bản bền");
        assert_eq!(
            url,
            "https://cdn.aorizon.cn/output/720p_h264/aaa-bbb/output/video.mp4?v=2"
        );
    }

    #[test]
    fn hw_falls_back_to_signed() {
        let (url, durable) = find_hw_mp4(HW_DONE_SIGNED_ONLY).expect("phải bắt được URL ký");
        assert!(!durable, "phải là link ký (chưa bền)");
        assert!(url.contains("output.mp4?auth_key="));
    }

    #[test]
    fn hw_none_while_running() {
        assert!(find_hw_mp4(HW_RUNNING).is_none(), "đang chạy thì chưa có URL");
    }

    #[test]
    fn hw_taskid_parse() {
        let v: serde_json::Value = serde_json::from_str(HW_DONE).unwrap();
        let id = v.get("data").and_then(|d| d.get("taskId")).and_then(|i| i.as_i64());
        assert_eq!(id, Some(908862624));
    }

    #[test]
    fn json_field_skips_null() {
        // "resultVideoUrl":null ở top-level phải bị bỏ qua, lấy cái lồng bên trong.
        let u = json_string_field(HW_DONE_SIGNED_ONLY, "resultVideoUrl").unwrap();
        assert!(u.starts_with("https://"));
    }
}
