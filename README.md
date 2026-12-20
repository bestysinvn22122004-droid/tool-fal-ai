# wavespeed-login

Tool Rust (`chromiumoxide` + `egui`) đăng nhập Google rồi đăng nhập `wavespeed.ai` bằng Google, lưu lại profile Chrome để dùng tiếp.

## Cách chống bị Google chặn

Google từ chối đăng nhập trên trình duyệt bị điều khiển tự động ("Trình duyệt hoặc ứng dụng này có thể không an toàn"). Để tránh, tool làm giống tool migoo:

1. **Tự chạy Chrome THẬT của máy** (`chrome.exe`) với cổng debug, **không kèm cờ tự động hoá** (`--enable-automation`...), rồi **nối vào qua CDP**. Nhờ vậy `navigator.webdriver` vẫn là `false`.
2. **Ẩn các dấu vết còn lại** (`enable_stealth_mode`: webdriver, plugins, webgl, permissions, window.chrome; thêm `navigator.languages = vi-VN`), giữ nguyên User-Agent thật.

Đã kiểm chứng: với cách này, Google nhận email và chuyển sang trang nhập mật khẩu bình thường (không còn màn hình chặn).

Khi Google vẫn đòi **xác minh danh tính** (2FA/OTP) hoặc gặp **ô Cloudflare** trên wavespeed, tool dừng tự động và báo dòng màu cam để bạn tự xử lý ngay trên cửa sổ Chrome đó.

## Giao diện

```powershell
cd D:\Company\tool_video
.\target\release\wavespeed-gui.exe
```

- Điền **Email Google** và **Mật khẩu** (để trống mật khẩu nếu muốn tự gõ trên Chrome).
- Bấm **▶ Đăng nhập Google + WaveSpeed**.
- Theo dõi khung **Nhật ký**; dòng màu cam là việc bạn cần làm tay.

Các nút khác: **Chỉ Google**, **Chỉ WaveSpeed**, **Mở Chrome với profile**, **Lưu**, **Dừng / Đóng trình duyệt**.

Mật khẩu được lưu vào `config.toml` (dạng chữ thường). File này đã nằm trong `.gitignore`.

## CLI

```powershell
.\target\release\wavespeed-login.exe            # Google + WaveSpeed
.\target\release\wavespeed-login.exe google     # chỉ đăng nhập Google, lưu profile
.\target\release\wavespeed-login.exe wavespeed  # chỉ đăng nhập WaveSpeed
.\target\release\wavespeed-login.exe open       # mở Chrome thường với profile
```

## Build

```powershell
cargo build --release
```

Toolchain `x86_64-pc-windows-gnu`; cần `dlltool` và `as` của MinGW-w64 (gói WinLibs) trong PATH. Tắt `wavespeed-gui.exe` trước khi build lại (Windows khoá file exe đang chạy).

## Lưu ý

- Mỗi profile chỉ mở được ở một cửa sổ Chrome tại một thời điểm.
- Lần đầu Google có thể đòi xác minh; làm tay 1 lần, sau đó profile nhớ máy, lần sau vào thẳng.
