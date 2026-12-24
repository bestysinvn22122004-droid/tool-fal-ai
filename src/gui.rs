// Không bật cửa sổ console khi chạy bản release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{path::PathBuf, time::Duration};

use anyhow::Result;
use eframe::egui::{self, Color32, RichText};
use tokio::{runtime::Runtime, sync::watch, task::JoinHandle};
use wavespeed_login::{
    log_file_path, log_line, mail_shop_buy, mail_shop_check, open_chrome_clean, run_both_batch,
    run_fal_batch, run_happywan_batch, run_job, take_logs, Config, MailBuyResult, MailCheckResult,
    MailProduct, FAL_DEFAULT_MODEL, FAL_DEFAULT_NAME_TEMPLATE, FAL_DEFAULT_VIDEO_DIR, Job,
    PromptSpec,
};

/// Các model fal thường dùng (nhãn đúng như dropdown trên web).
const FAL_MODELS: &[&str] = &[
    "H3 Max Text to Video",
    "H3 Max Image to Video",
    "MiniMax H3 Max Keyframes",
    "H3 Max Turbo Reference to Video",
];

/// Màu nhấn giống migoo (tím).
const ACCENT: Color32 = Color32::from_rgb(124, 58, 237);

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Accounts,
    Run,
}

#[derive(Clone, Copy)]
enum BatchTarget {
    Fal,
    HappyWan,
    Both,
}

struct Running {
    label: String,
    handle: JoinHandle<Result<()>>,
    stop: watch::Sender<bool>,
}

struct App {
    config_path: PathBuf,
    /// File accounts.txt (giống migoo) — nguồn chính của danh sách tài khoản.
    accounts_path: PathBuf,
    cfg: Config,
    /// Mỗi dòng một tài khoản dạng "email|password".
    accounts: String,
    /// Prompt + số video cho mỗi prompt.
    prompts: Vec<PromptSpec>,
    /// Model fal mặc định chọn trong dropdown.
    fal_model: String,
    /// Thư mục lưu video tải về.
    video_dir: String,
    /// Mẫu tên file video.
    video_name: String,
    /// URL mở trong tab Chrome sạch.
    chrome_url: String,
    /// Mua acc API (gmailvip / 1trieumail).
    mail_provider: String,
    mail_api_key: String,
    mail_product_id: String,
    mail_buy_qty: u32,
    mail_balance: String,
    mail_products: Vec<MailProduct>,
    mail_check_task: Option<JoinHandle<Result<MailCheckResult>>>,
    mail_buy_task: Option<JoinHandle<Result<MailBuyResult>>>,
    /// Tab đang xem.
    tab: Tab,
    rt: Runtime,
    running: Vec<Running>,
    logs: Vec<String>,
    status: (String, Color32),
}

/// Ưu tiên config.toml ở thư mục hiện tại, không có thì cạnh file exe.
fn find_config_path() -> PathBuf {
    let cwd = PathBuf::from("config.toml");
    if cwd.exists() {
        return std::env::current_dir().unwrap_or_default().join(cwd);
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("config.toml")))
        .unwrap_or(cwd)
}

/// Tách khung nhập tài khoản thành danh sách (email, password). Bỏ dòng trống và dòng #.
fn parse_accounts(text: &str) -> Vec<(String, String)> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| match l.split_once('|') {
            Some((e, p)) => (e.trim().to_string(), p.trim().to_string()),
            None => (l.to_string(), String::new()),
        })
        .filter(|(e, _)| e.contains('@'))
        .collect()
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        load_fonts(&cc.egui_ctx);
        let config_path = find_config_path();
        let (mut cfg, status) = match Config::read(&config_path) {
            Ok(c) => (c, (format!("Config: {}", config_path.display()), Color32::GRAY)),
            Err(e) => (Config::default(), (format!("Lỗi đọc config: {e:#}"), Color32::RED)),
        };

        // Tài khoản: ưu tiên file accounts.txt (giống migoo); nếu chưa có thì dựng từ config.
        let accounts_path = config_path
            .parent()
            .map(|d| d.join("accounts.txt"))
            .unwrap_or_else(|| PathBuf::from("accounts.txt"));
        let mut accounts = std::fs::read_to_string(&accounts_path).unwrap_or_default();
        if accounts.trim().is_empty() {
            accounts = cfg.accounts.join("\n");
        }
        if accounts.trim().is_empty()
            && !cfg.email.is_empty()
            && cfg.email != "ban@gmail.com"
            && cfg.email.contains('@')
        {
            accounts = if cfg.password.is_empty() {
                cfg.email.clone()
            } else {
                format!("{}|{}", cfg.email, cfg.password)
            };
        }

        let mut prompts = cfg.prompts.clone();
        if prompts.is_empty() {
            prompts.push(PromptSpec::default());
        }
        let fal_model = cfg
            .fal_model
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| FAL_DEFAULT_MODEL.to_string());
        let video_dir = cfg
            .video_dir
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| FAL_DEFAULT_VIDEO_DIR.to_string());
        let video_name = cfg
            .video_name
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| FAL_DEFAULT_NAME_TEMPLATE.to_string());
        if cfg.email == "ban@gmail.com" {
            cfg.email.clear();
        }

        let mail_provider = cfg
            .mail_provider
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "gmailvip".to_string());
        let mail_api_key = cfg.mail_api_key.clone().unwrap_or_default();
        let mail_product_id = cfg.mail_product_id.clone().unwrap_or_default();

        Self {
            config_path,
            accounts_path,
            cfg,
            accounts,
            prompts,
            fal_model,
            video_dir,
            video_name,
            chrome_url: "https://fal.ai/login".to_string(),
            mail_provider,
            mail_api_key,
            mail_product_id,
            mail_buy_qty: 1,
            mail_balance: String::new(),
            mail_products: Vec::new(),
            mail_check_task: None,
            mail_buy_task: None,
            tab: Tab::Accounts,
            rt: Runtime::new().expect("không tạo được tokio runtime"),
            running: Vec::new(),
            logs: Vec::new(),
            status,
        }
    }

    /// Dồn khung nhập trên UI vào cfg trước khi lưu/chạy.
    fn sync_to_cfg(&mut self) {
        self.cfg.accounts = self
            .accounts
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect();
        self.cfg.prompts = self
            .prompts
            .iter()
            .filter(|p| !p.text.trim().is_empty())
            .cloned()
            .collect();
        self.cfg.fal_model = Some(self.fal_model.clone());
        self.cfg.video_dir = Some(self.video_dir.clone());
        self.cfg.video_name = Some(self.video_name.clone());
        self.cfg.mail_provider = Some(self.mail_provider.clone());
        self.cfg.mail_api_key = Some(self.mail_api_key.trim().to_string());
        self.cfg.mail_product_id = Some(self.mail_product_id.clone());
    }

    fn save(&mut self) -> Result<()> {
        let _ = std::fs::write(&self.accounts_path, &self.accounts);
        self.sync_to_cfg();
        self.cfg.save(&self.config_path)
    }

    /// Lưu tài khoản ra accounts.txt (+ config) và trả về đường dẫn để báo.
    fn save_accounts(&mut self) -> Result<String> {
        self.save()?;
        Ok(self.accounts_path.display().to_string())
    }

    /// Xoá 1 dòng tài khoản theo chỉ số dòng trong khung, rồi lưu lại.
    fn remove_account_line(&mut self, line_idx: usize) {
        let kept: Vec<String> = self
            .accounts
            .lines()
            .enumerate()
            .filter(|(i, _)| *i != line_idx)
            .map(|(_, l)| l.to_string())
            .collect();
        self.accounts = kept.join("\n");
        let _ = self.save();
    }

    fn active_prompts(&self) -> Vec<PromptSpec> {
        self.prompts
            .iter()
            .filter(|p| !p.text.trim().is_empty())
            .cloned()
            .collect()
    }

    /// Mở Chrome sạch cho 1 email tại URL chỉ định và cập nhật thanh trạng thái.
    fn open_site_chrome(&mut self, email: &str, url: &str, site_label: &str) {
        self.status = match open_chrome_clean(&self.cfg, email, url) {
            Ok(()) => (format!("Đã mở Chrome {site_label}: {email}"), Color32::GRAY),
            Err(e) => (format!("Lỗi mở Chrome {site_label}: {e:#}"), Color32::RED),
        };
    }

    /// Profile của tài khoản đã tồn tại trên đĩa chưa (đã từng đăng nhập/tạo).
    fn profile_exists(&self, email: &str) -> bool {
        if email.trim().is_empty() {
            return false;
        }
        self.cfg.for_account(email.trim(), "").profile_dir_abs().exists()
    }

    // ------------------------------------------------------------ TAB: Tài khoản
    fn accounts_tab(&mut self, ui: &mut egui::Ui, busy: bool) {
        // Khung thêm/dán tài khoản.
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("Thêm / dán tài khoản").strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let n = parse_accounts(&self.accounts).len();
                    ui.label(RichText::new(format!("{n} tài khoản")).strong().color(ACCENT));
                });
            });
            ui.label(
                RichText::new("Mỗi dòng: email|password  •  dòng bắt đầu bằng # sẽ bỏ qua").weak(),
            );
            ui.add_enabled_ui(!busy, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut self.accounts)
                        .hint_text("acc@gmail.com|matkhau\n# ghi chú")
                        .desired_rows(4)
                        .desired_width(f32::INFINITY)
                        .font(egui::TextStyle::Monospace),
                );
                ui.horizontal(|ui| {
                    if ui.button("💾 Lưu").clicked() {
                        self.status = match self.save_accounts() {
                            Ok(p) => (format!("Đã lưu {p}"), Color32::GRAY),
                            Err(e) => (format!("Lỗi: {e:#}"), Color32::RED),
                        };
                    }
                    if ui.button("Tab → |").clicked() {
                        let converted: Vec<String> = self
                            .accounts
                            .lines()
                            .map(|l| {
                                let t = l.trim();
                                if t.is_empty() || t.starts_with('#') {
                                    t.to_string()
                                } else if t.contains('\t') {
                                    t.split('\t')
                                        .map(str::trim)
                                        .filter(|s| !s.is_empty())
                                        .collect::<Vec<_>>()
                                        .join("|")
                                } else {
                                    t.to_string()
                                }
                            })
                            .collect();
                        self.accounts = converted.join("\n");
                        self.status = ("Đã chuyển Tab → |".into(), Color32::GRAY);
                    }
                    if ui.button("Dọn trống & trùng").clicked() {
                        let mut seen = std::collections::HashSet::new();
                        let mut cleaned = Vec::new();
                        for l in self.accounts.lines() {
                            let t = l.trim();
                            if t.is_empty() {
                                continue;
                            }
                            if t.starts_with('#') {
                                cleaned.push(t.to_string());
                                continue;
                            }
                            let key = t.split('|').next().unwrap_or("").trim().to_lowercase();
                            if !key.is_empty() && seen.insert(key) {
                                cleaned.push(t.to_string());
                            }
                        }
                        self.accounts = cleaned.join("\n");
                        let _ = self.save_accounts();
                        self.status = ("Đã dọn trống & lọc trùng tài khoản".into(), Color32::GRAY);
                    }
                    if ui.button("🗑 Xoá hết").clicked() {
                        self.accounts.clear();
                        let _ = self.save_accounts();
                        self.status = ("Đã xoá toàn bộ danh sách tài khoản".into(), Color32::GRAY);
                    }
                    if ui.button("📝 Notepad").clicked() {
                        let _ = self.save_accounts();
                        let _ = std::process::Command::new("notepad.exe")
                            .arg(self.accounts_path.as_os_str())
                            .spawn();
                    }
                });
            });
        });

        ui.add_space(6.0);
        // Khung mua acc API (gmailvip.vn / 1trieumail.com).
        egui::CollapsingHeader::new(RichText::new("🛒 Mua acc API (gmailvip.vn / 1trieumail.com)").strong())
            .default_open(false)
            .show(ui, |ui| {
                let shop_busy = self.mail_check_task.is_some() || self.mail_buy_task.is_some();
                ui.add_enabled_ui(!shop_busy, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Web:");
                        egui::ComboBox::from_id_salt("mail_provider")
                            .width(120.0)
                            .selected_text(if self.mail_provider == "1trieumail" {
                                "1trieumail.com"
                            } else {
                                "gmailvip.vn"
                            })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut self.mail_provider,
                                    "gmailvip".to_string(),
                                    "gmailvip.vn",
                                );
                                ui.selectable_value(
                                    &mut self.mail_provider,
                                    "1trieumail".to_string(),
                                    "1trieumail.com",
                                );
                            });
                        ui.label("API Key:");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.mail_api_key)
                                .desired_width(240.0)
                                .password(true)
                                .hint_text("Dán API Key..."),
                        );
                        if ui.button("🔄 Kiểm tra & Tải gói").clicked() {
                            let _ = self.save();
                            let prov = self.mail_provider.clone();
                            let key = self.mail_api_key.trim().to_string();
                            self.mail_check_task = Some(self.rt.spawn_blocking(move || {
                                mail_shop_check(&prov, &key)
                            }));
                            self.status = (
                                "Đang kiểm tra số dư & tải gói mail...".into(),
                                Color32::from_rgb(40, 120, 220),
                            );
                        }
                    });
                    if !self.mail_balance.is_empty() {
                        ui.label(RichText::new(&self.mail_balance).color(Color32::from_rgb(30, 150, 70)));
                    }
                    ui.horizontal(|ui| {
                        let selected_label = self
                            .mail_products
                            .iter()
                            .find(|p| p.id == self.mail_product_id)
                            .map(|p| format!("{} ({}đ | còn {})", p.name, p.price, p.amount))
                            .unwrap_or_else(|| {
                                if self.mail_products.is_empty() {
                                    "(Bấm Kiểm tra & Tải gói trước)".to_string()
                                } else {
                                    "Chọn gói mail...".to_string()
                                }
                            });
                        ui.label("Gói:");
                        egui::ComboBox::from_id_salt("mail_product")
                            .width(290.0)
                            .selected_text(selected_label)
                            .show_ui(ui, |ui| {
                                for p in &self.mail_products {
                                    let lbl = format!(
                                        "{} — {}đ (còn {})",
                                        p.name, p.price, p.amount
                                    );
                                    ui.selectable_value(
                                        &mut self.mail_product_id,
                                        p.id.clone(),
                                        lbl,
                                    );
                                }
                            });
                        ui.label("SL:");
                        ui.add(egui::DragValue::new(&mut self.mail_buy_qty).range(1..=50));
                        if ui.button("🛒 Mua & Thêm acc").clicked() {
                            let _ = self.save();
                            let prov = self.mail_provider.clone();
                            let key = self.mail_api_key.trim().to_string();
                            let pid = self.mail_product_id.clone();
                            let qty = self.mail_buy_qty;
                            self.mail_buy_task = Some(self.rt.spawn_blocking(move || {
                                mail_shop_buy(&prov, &key, &pid, qty)
                            }));
                            self.status = (
                                format!("Đang mua {qty} acc qua API..."),
                                Color32::from_rgb(40, 120, 220),
                            );
                        }
                    });
                });
            });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("URL khi mở Chrome:");
            ui.add(egui::TextEdit::singleline(&mut self.chrome_url).desired_width(360.0));
        });
        ui.add_space(4.0);
        ui.label(RichText::new("Danh sách tài khoản — mở Chrome sạch / xoá từng acc:").strong());

        // Danh sách từng tài khoản (cuộn riêng).
        let lines: Vec<String> = self.accounts.lines().map(|s| s.to_string()).collect();
        let mut delete: Option<usize> = None;
        let mut rows = 0;
        egui::ScrollArea::vertical()
            .id_salt("acc_list")
            .max_height(260.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (idx, line) in lines.iter().enumerate() {
                    let t = line.trim();
                    if t.is_empty() || t.starts_with('#') {
                        continue;
                    }
                    let email = t.split('|').next().unwrap_or("").trim().to_string();
                    if !email.contains('@') {
                        continue;
                    }
                    rows += 1;
                    let has = self.profile_exists(&email);
                    ui.horizontal(|ui| {
                        let (dot, col) = if has {
                            ("●", Color32::from_rgb(30, 150, 70))
                        } else {
                            ("○", Color32::from_rgb(200, 120, 0))
                        };
                        ui.label(RichText::new(dot).color(col));
                        ui.label(RichText::new(&email).monospace());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("🗑 Xoá").clicked() {
                                delete = Some(idx);
                            }
                            if ui.button("🌐 Mở URL").clicked() {
                                let url = self.chrome_url.clone();
                                self.open_site_chrome(&email, &url, "URL");
                            }
                            if ui.button("🎬 Chrome fal.ai").clicked() {
                                self.open_site_chrome(&email, "https://fal.ai/agent", "fal.ai");
                            }
                            if ui.button("🐳 Chrome HappyWan").clicked() {
                                self.open_site_chrome(&email, "https://www.happywan.com/", "HappyWan");
                            }
                        });
                    });
                }
                if rows == 0 {
                    ui.label(
                        RichText::new("(chưa có tài khoản — thêm ở ô trên rồi bấm Lưu)").weak(),
                    );
                }
            });
        if let Some(i) = delete {
            self.remove_account_line(i);
        }
    }

    // ------------------------------------------------------------ TAB: Prompt & Chạy
    fn run_tab(&mut self, ui: &mut egui::Ui, busy: bool) {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("Prompt + số video").strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let n = self.active_prompts().len();
                    ui.label(RichText::new(format!("{n} prompt")).strong().color(ACCENT));
                });
            });
            ui.label(
                RichText::new("Mỗi prompt tạo 'số' clip. Mỗi tài khoản chạy tất cả prompt.").weak(),
            );
            ui.add_enabled_ui(!busy, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Model:");
                    egui::ComboBox::from_id_salt("fal_model")
                        .width(260.0)
                        .selected_text(self.fal_model.clone())
                        .show_ui(ui, |ui| {
                            for m in FAL_MODELS {
                                ui.selectable_value(&mut self.fal_model, m.to_string(), *m);
                            }
                        });
                });
                ui.horizontal(|ui| {
                    ui.label("Thư mục lưu:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.video_dir)
                            .desired_width(130.0)
                            .hint_text("videos"),
                    );
                    ui.label("Tên file:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.video_name)
                            .desired_width(170.0)
                            .hint_text("{email}_video"),
                    );
                    if ui.button("📂 Mở thư mục").clicked() {
                        let raw = PathBuf::from(self.video_dir.trim());
                        let dir = if raw.is_absolute() { raw } else { self.cfg.base_dir.join(raw) };
                        let _ = std::fs::create_dir_all(&dir);
                        let _ = std::process::Command::new("explorer.exe").arg(dir).spawn();
                    }
                });
                ui.label(
                    RichText::new(
                        "Tên file: {email} {model} {chat} {date} {prompt} · trùng tên tự thêm _2, _3",
                    )
                    .weak()
                    .small(),
                );
                let mut remove: Option<usize> = None;
                egui::ScrollArea::vertical()
                    .id_salt("prompt_list")
                    .max_height(170.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (i, p) in self.prompts.iter_mut().enumerate() {
                            ui.horizontal(|ui| {
                                let w = (ui.available_width() - 150.0).max(160.0);
                                ui.add(
                                    egui::TextEdit::multiline(&mut p.text)
                                        .hint_text("mô tả video...")
                                        .desired_rows(1)
                                        .desired_width(w)
                                        .font(egui::TextStyle::Monospace),
                                );
                                ui.label("số:");
                                ui.add(egui::DragValue::new(&mut p.count).range(1..=50));
                                if ui.small_button("✕").clicked() {
                                    remove = Some(i);
                                }
                            });
                        }
                    });
                if let Some(i) = remove {
                    self.prompts.remove(i);
                }
                if self.prompts.is_empty() {
                    self.prompts.push(PromptSpec::default());
                }
                if ui.button("➕ Thêm prompt").clicked() {
                    self.prompts.push(PromptSpec::default());
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("Chờ tối đa (giây):");
                    ui.add(egui::DragValue::new(&mut self.cfg.manual_timeout_secs).range(30..=3600));
                });
            });
        });

        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(!busy, |ui| {
                if ui
                    .add(egui::Button::new(
                        RichText::new("🚀 Chạy TẤT CẢ fal.ai (A→Z)").strong(),
                    ))
                    .clicked()
                {
                    self.start_batch(BatchTarget::Fal);
                }
                if ui
                    .add(egui::Button::new(
                        RichText::new("🚀 Chạy TẤT CẢ HappyWan (A→Z)").strong(),
                    ))
                    .clicked()
                {
                    self.start_batch(BatchTarget::HappyWan);
                }
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("🔥 Chạy TẤT CẢ CẢ 2 WEB (fal.ai + HappyWan)")
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(ACCENT),
                    )
                    .clicked()
                {
                    self.start_batch(BatchTarget::Both);
                }
                if ui.button("🔑 Google (dòng 1)").clicked() {
                    self.start(Job::Google);
                }
                if ui.button("🐳 Login HappyWan (dòng 1)").clicked() {
                    self.start(Job::Happywan);
                }
                if ui.button("Đăng nhập fal (dòng 1)").clicked() {
                    self.start(Job::Fal);
                }
                if ui.button("Lưu cookie fal (dòng 1)").clicked() {
                    self.start(Job::FalCookies);
                }
                if ui.button("🐳 Tạo + tải HappyWan (dòng 1)").clicked() {
                    self.start(Job::Capture);
                }
                if ui.button("Lưu cấu hình").clicked() {
                    self.status = match self.save() {
                        Ok(()) => (format!("Đã lưu {}", self.config_path.display()), Color32::GRAY),
                        Err(e) => (format!("Lỗi: {e:#}"), Color32::RED),
                    };
                }
            });
            let first_email = parse_accounts(&self.accounts)
                .into_iter()
                .next()
                .map(|(e, _)| e)
                .unwrap_or_default();
            if ui.button("🐳 Mở Chrome HappyWan").clicked() {
                self.open_site_chrome(&first_email, "https://www.happywan.com/", "HappyWan");
            }
            if ui.button("🎬 Mở Chrome fal.ai").clicked() {
                self.open_site_chrome(&first_email, "https://fal.ai/agent", "fal.ai");
            }
            if busy && ui.button("■ Dừng tất cả").clicked() {
                for r in &self.running {
                    let _ = r.stop.send(true);
                }
            }
        });
    }

    /// Chạy tất cả tài khoản song song trên fal.ai, HappyWan, hoặc cả 2 web từ A->Z.
    fn start_batch(&mut self, target: BatchTarget) {
        if let Err(e) = self.save() {
            self.status = (format!("Không lưu được config: {e:#}"), Color32::RED);
            return;
        }
        let accounts = parse_accounts(&self.accounts);
        if accounts.is_empty() {
            self.status = ("Chưa có tài khoản hợp lệ (email|password mỗi dòng)".into(), Color32::RED);
            return;
        }
        let prompts = self.active_prompts();
        if prompts.is_empty() {
            self.status = ("Chưa có prompt nào".into(), Color32::RED);
            return;
        }
        let total_videos: u32 = prompts.iter().map(|p| p.count).sum();
        for (email, password) in accounts {
            let cfg = self.cfg.for_account(&email, &password);
            let prompts = prompts.clone();
            let (tx, rx) = watch::channel(false);
            let handle = match target {
                BatchTarget::Fal => self.rt.spawn(async move { run_fal_batch(&cfg, prompts, rx).await }),
                BatchTarget::HappyWan => {
                    self.rt.spawn(async move { run_happywan_batch(&cfg, prompts, rx).await })
                }
                BatchTarget::Both => self.rt.spawn(async move { run_both_batch(&cfg, prompts, rx).await }),
            };
            self.running.push(Running { label: email, handle, stop: tx });
        }
        let site = match target {
            BatchTarget::Fal => "fal.ai (A→Z)",
            BatchTarget::HappyWan => "HappyWan (A→Z + xóa logo)",
            BatchTarget::Both => "CẢ 2 WEB (fal.ai + HappyWan)",
        };
        self.status = (
            format!("Đang chạy {site}: {} tài khoản × {} video...", self.running.len(), total_videos),
            Color32::from_rgb(40, 120, 220),
        );
    }

    /// Chạy một job đơn (đăng nhập / cookie...) trên tài khoản ở DÒNG ĐẦU.
    fn start(&mut self, job: Job) {
        if let Err(e) = self.save() {
            self.status = (format!("Không lưu được config: {e:#}"), Color32::RED);
            return;
        }
        let accounts = parse_accounts(&self.accounts);
        let cfg = match accounts.first() {
            Some((e, p)) => self.cfg.for_account(e, p),
            None if job == Job::Open || job == Job::FalApiNoChrome => self.cfg.clone(),
            None => {
                self.status = ("Chưa có tài khoản hợp lệ ở dòng đầu".into(), Color32::RED);
                return;
            }
        };
        if job != Job::Open && job != Job::FalApiNoChrome {
            if let Err(e) = cfg.validate() {
                self.status = (e.to_string(), Color32::RED);
                return;
            }
        }
        let label = cfg.email.clone();
        let (tx, rx) = watch::channel(false);
        let handle = self.rt.spawn(async move { run_job(&cfg, job, rx, || {}).await });
        self.running.push(Running { label, handle, stop: tx });
        self.status = (format!("Đang chạy: {}", job_name(job)), Color32::from_rgb(40, 120, 220));
    }

    fn poll_jobs(&mut self) {
        if let Some(h) = self.mail_check_task.take() {
            if h.is_finished() {
                match self.rt.block_on(h) {
                    Ok(Ok(res)) => {
                        self.mail_balance = format!(
                            "Tài khoản: {} | Số dư: {}",
                            res.username, res.money_raw
                        );
                        self.mail_products = res.products;
                        if self.mail_product_id.is_empty()
                            || !self.mail_products.iter().any(|p| p.id == self.mail_product_id)
                        {
                            if let Some(first) = self
                                .mail_products
                                .iter()
                                .find(|p| p.amount > 0)
                                .or_else(|| self.mail_products.first())
                            {
                                self.mail_product_id = first.id.clone();
                            }
                        }
                        self.status = (
                            format!("Đã tải {} gói mail.", self.mail_products.len()),
                            Color32::from_rgb(30, 150, 70),
                        );
                    }
                    Ok(Err(e)) => {
                        self.status = (format!("Lỗi API mail: {e:#}"), Color32::RED);
                    }
                    Err(e) => {
                        self.status = (format!("Lỗi nội bộ: {e}"), Color32::RED);
                    }
                }
            } else {
                self.mail_check_task = Some(h);
            }
        }
        if let Some(h) = self.mail_buy_task.take() {
            if h.is_finished() {
                match self.rt.block_on(h) {
                    Ok(Ok(res)) => {
                        let count = res.lines.len();
                        if !res.lines.is_empty() {
                            if !self.accounts.trim_end().is_empty() {
                                self.accounts.push('\n');
                            }
                            self.accounts.push_str(&res.lines.join("\n"));
                            let _ = self.save_accounts();
                        }
                        if !res.money_raw.is_empty() {
                            self.mail_balance = format!("Số dư còn lại: {}", res.money_raw);
                        }
                        log_line(format!("[Mua acc API] {} — đã thêm {count} acc", res.msg));
                        self.status = (
                            format!("✅ Đã mua & thêm {count} acc vào danh sách!"),
                            Color32::from_rgb(30, 150, 70),
                        );
                    }
                    Ok(Err(e)) => {
                        self.status = (format!("Lỗi mua acc: {e:#}"), Color32::RED);
                    }
                    Err(e) => {
                        self.status = (format!("Lỗi nội bộ: {e}"), Color32::RED);
                    }
                }
            } else {
                self.mail_buy_task = Some(h);
            }
        }
        let mut done = Vec::new();
        for (i, r) in self.running.iter().enumerate() {
            if r.handle.is_finished() {
                done.push(i);
            }
        }
        for i in done.into_iter().rev() {
            let r = self.running.remove(i);
            let msg = match self.rt.block_on(r.handle) {
                Ok(Ok(())) => (format!("Xong: {}", r.label), Color32::from_rgb(30, 150, 70)),
                Ok(Err(e)) => (format!("Lỗi [{}]: {e:#}", r.label), Color32::RED),
                Err(e) => {
                    log_line(format!("Lỗi nội bộ [{}]: {e}", r.label));
                    (format!("Lỗi nội bộ [{}]: {e}", r.label), Color32::RED)
                }
            };
            self.status = msg;
        }
    }
}

fn job_name(job: Job) -> &'static str {
    match job {
        Job::Run => "Đăng nhập Google + WaveSpeed",
        Job::Google => "Đăng nhập Google",
        Job::Wavespeed => "Đăng nhập WaveSpeed",
        Job::Happywan => "Đăng nhập HappyWan",
        Job::Capture => "HappyWan: chờ bấm tạo → tự poll + tải",
        Job::HappywanInspect => "Soi API HappyWan",
        Job::Fal => "Đăng nhập fal.ai",
        Job::FalCapture => "Tạo video (bấm thật) + tải về",
        Job::FalApi => "Tạo video qua API fal",
        Job::FalCookies => "Lưu cookie fal",
        Job::FalApiNoChrome => "Tạo video KHÔNG mở Chrome",
        Job::FalInspect => "Soi DOM /agent",
        Job::Open => "Mở Chrome",
    }
}

/// Dùng Segoe UI của Windows để hiển thị tiếng Việt đẹp.
fn load_fonts(ctx: &egui::Context) {
    let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") else {
        return;
    };
    ctx.add_font(egui::epaint::text::FontInsert::new(
        "segoe-ui",
        egui::FontData::from_owned(bytes),
        vec![
            egui::epaint::text::InsertFontFamily {
                family: egui::FontFamily::Proportional,
                priority: egui::epaint::text::FontPriority::Highest,
            },
            egui::epaint::text::InsertFontFamily {
                family: egui::FontFamily::Monospace,
                priority: egui::epaint::text::FontPriority::Lowest,
            },
        ],
    ));
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_jobs();
        self.logs.extend(take_logs());
        if !self.running.is_empty()
            || self.mail_check_task.is_some()
            || self.mail_buy_task.is_some()
        {
            ui.ctx().request_repaint_after(Duration::from_millis(300));
        }
        let busy = !self.running.is_empty();

        egui::CentralPanel::default().show(ui, |ui| {
            // Thanh tab
            ui.horizontal(|ui| {
                ui.heading("fal.ai batch");
                ui.separator();
                ui.selectable_value(&mut self.tab, Tab::Accounts, RichText::new("👤 Tài khoản").size(15.0));
                ui.selectable_value(&mut self.tab, Tab::Run, RichText::new("🎬 Prompt & Chạy").size(15.0));
            });
            ui.separator();

            match self.tab {
                Tab::Accounts => self.accounts_tab(ui, busy),
                Tab::Run => self.run_tab(ui, busy),
            }

            // Trạng thái + Nhật ký luôn hiển thị ở dưới.
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if busy {
                    ui.spinner();
                    ui.label(format!("({} đang chạy)", self.running.len()));
                }
                ui.label(RichText::new(&self.status.0).color(self.status.1));
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(RichText::new("Nhật ký").strong());
                if ui.small_button("Xoá").clicked() {
                    self.logs.clear();
                }
                if ui.small_button("📋 Copy").clicked() {
                    ui.ctx().copy_text(self.logs.join("\n"));
                    self.status = ("Đã copy nhật ký vào clipboard".into(), Color32::GRAY);
                }
                if ui.small_button("📄 File log").clicked() {
                    let path = log_file_path();
                    let _ = std::process::Command::new("cmd")
                        .args(["/C", "start", "", &path.to_string_lossy()])
                        .spawn();
                }
            });
            egui::ScrollArea::vertical()
                .id_salt("log_list")
                .max_height(150.0)
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    for line in &self.logs {
                        let text = RichText::new(line);
                        let text = if line.starts_with(">>>") {
                            text.color(Color32::from_rgb(220, 140, 0)).strong()
                        } else if line.starts_with("Lỗi") {
                            text.color(Color32::RED)
                        } else {
                            text
                        };
                        ui.label(text);
                    }
                });
        });
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Tạo video fal.ai")
            .with_inner_size([700.0, 680.0])
            .with_min_inner_size([520.0, 420.0]),
        ..Default::default()
    };
    eframe::run_native("Tạo video fal.ai", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}
