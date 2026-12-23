# -*- coding: utf-8 -*-
"""
Client tích hợp API mua mail tự động (hỗ trợ gmailvip.vn & 1trieumail.com).
Luôn chuẩn hoá đầu ra thành đúng định dạng email|password (không kèm link login).
"""

import html
import json
import re
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid
from pathlib import Path

import requests

BASE_URL = "https://gmailvip.vn"
DEFAULT_TIMEOUT = 25
DEFAULT_UA = (
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) "
    "AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36"
)

MAIL_PROVIDERS = [
    {
        "id": "gmailvip",
        "label": "gmailvip.vn",
        "base_url": "https://gmailvip.vn",
        "config_key": "gmailvip",
        "log_tag": "GmailVIP",
        "doc_url": "https://gmailvip.vn/client/document-api",
        "placeholder": "Dán API Key (32 ký tự) lấy ở /client/document-api trên gmailvip.vn...",
    },
    {
        "id": "1trieumail",
        "label": "1trieumail.com",
        "base_url": "https://1trieumail.com",
        "config_key": "1trieumail",
        "log_tag": "1TrieuMail",
        "doc_url": "https://1trieumail.com/document-api",
        "placeholder": "Dán API Key lấy ở trang /document-api trên 1trieumail.com...",
    },
]
_PROVIDER_BY_KEY = {}
for _prov in MAIL_PROVIDERS:
    for _alias in (_prov["id"], _prov["label"], _prov["config_key"]):
        _PROVIDER_BY_KEY[_alias.lower()] = _prov


def get_mail_provider(provider_id: str | None = None) -> dict:
    """Trả về thông tin cấu hình của nhà cung cấp mail (mặc định: gmailvip.vn)."""
    key = str(provider_id or "").strip().lower()
    return dict(_PROVIDER_BY_KEY.get(key) or MAIL_PROVIDERS[0])


class GmailvipApiError(RuntimeError):
    """Lỗi khi gọi API mua mail (gmailvip.vn / 1trieumail.com)."""


class MailServerRejectedError(GmailvipApiError):
    """Server trả về từ chối rõ ràng (JSON error hoặc alert HTML), an toàn để thử kênh dự phòng."""


class MailWebAuthRequiredError(GmailvipApiError):
    """Phiên đăng nhập Web chưa có hoặc đã hết hạn."""


class _CloudflareChallengeError(GmailvipApiError):
    """Bị Cloudflare JS challenge chặn ở requests."""


MailShopApiError = GmailvipApiError

BUY_MODE_WEB = "web"
BUY_MODE_API = "api"


def normalize_buy_mode(raw: str | None) -> str:
    val = str(raw or "").strip().lower()
    if val in (BUY_MODE_WEB, "web_session", "websession"):
        return BUY_MODE_WEB
    return BUY_MODE_API


def _to_number(val, fallback=0.0):
    if val is None or val == "":
        return fallback
    try:
        cleaned = re.sub(r"\s*(?:vnd|vnđ|đ|₫)\s*$", "", str(val).strip(), flags=re.I)
        n = float(cleaned.replace(",", "").strip())
        return int(n) if n.is_integer() else n
    except (TypeError, ValueError):
        return fallback


def _to_int(val, fallback=0):
    n = _to_number(val, fallback)
    try:
        return int(n)
    except (TypeError, ValueError):
        return fallback


def build_multipart_form(fields: dict) -> tuple[bytes, str]:
    boundary = f"----MigooToolBoundary{uuid.uuid4().hex}"
    chunks = []
    for k, v in fields.items():
        safe_k = str(k).replace('"', '\\"')
        val_str = "" if v is None else str(v)
        chunks.append(f"--{boundary}\r\n".encode("utf-8"))
        chunks.append(
            f'Content-Disposition: form-data; name="{safe_k}"\r\n\r\n'.encode("utf-8")
        )
        chunks.append(val_str.encode("utf-8"))
        chunks.append(b"\r\n")
    chunks.append(f"--{boundary}--\r\n".encode("utf-8"))
    return b"".join(chunks), f"multipart/form-data; boundary={boundary}"


def _request_json(
    url: str,
    *,
    method: str = "GET",
    fields: dict | None = None,
    timeout: int = DEFAULT_TIMEOUT,
) -> dict:
    host_label = urllib.parse.urlparse(url).netloc or "API"
    headers = {"User-Agent": DEFAULT_UA, "Accept": "application/json, text/plain, */*"}
    data = None
    if method.upper() == "POST":
        body, content_type = build_multipart_form(fields or {})
        data = body
        headers["Content-Type"] = content_type

    req = urllib.request.Request(url, data=data, headers=headers, method=method.upper())
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            raw_text = resp.read().decode("utf-8-sig", errors="replace").strip()
    except urllib.error.HTTPError as exc:
        err_body = ""
        try:
            err_body = exc.read().decode("utf-8-sig", errors="replace").strip()
        except Exception:
            pass
        if err_body:
            try:
                parsed_err = json.loads(err_body)
                msg = parsed_err.get("msg") or parsed_err.get("message") or err_body
                raise MailServerRejectedError(f"HTTP {exc.code}: {msg}") from exc
            except json.JSONDecodeError:
                pass
        raise GmailvipApiError(f"Lỗi HTTP {exc.code} khi gọi {host_label}") from exc
    except urllib.error.URLError as exc:
        raise GmailvipApiError(f"Không kết nối được {host_label}: {exc.reason}") from exc
    except Exception as exc:
        raise GmailvipApiError(f"Lỗi mạng khi gọi {host_label}: {exc}") from exc

    try:
        parsed = json.loads(raw_text)
    except json.JSONDecodeError as exc:
        snippet = raw_text[:200].replace("\n", " ")
        raise GmailvipApiError(f"Phản hồi không phải JSON hợp lệ: {snippet}") from exc

    if not isinstance(parsed, dict):
        raise GmailvipApiError("Cấu trúc phản hồi API không hợp lệ.")

    status = str(parsed.get("status") or "").strip().lower()
    if status != "success":
        msg = str(parsed.get("msg") or parsed.get("message") or "API trả về lỗi").strip()
        raise MailServerRejectedError(msg)

    return parsed


EMAIL_STRICT_RE = re.compile(r"^[^@\s]+@[^@\s]+\.[^@\s]+$")


def extract_email_password_lines(raw_data) -> tuple[list[tuple[str, str]], list[str]]:
    """
    Trích xuất danh sách tài khoản từ field `data` của API mua hàng.
    Chỉ giữ đúng `email|password`, loại bỏ hoàn toàn link login hay cột phụ.
    """
    candidates = []
    if isinstance(raw_data, dict):
        nested = (
            raw_data.get("accounts")
            or raw_data.get("list")
            or raw_data.get("items")
            or raw_data.get("data")
        )
        if nested is not None:
            return extract_email_password_lines(nested)
        raw_data = [raw_data]

    if isinstance(raw_data, list):
        for item in raw_data:
            if isinstance(item, dict):
                em = str(
                    item.get("email")
                    or item.get("mail")
                    or item.get("username")
                    or item.get("user")
                    or ""
                ).strip()
                pw = str(
                    item.get("password")
                    or item.get("pass")
                    or item.get("mk")
                    or item.get("pwd")
                    or ""
                ).strip()
                if em and pw:
                    candidates.append(f"{em}|{pw}")
                else:
                    for alt_k in ("account", "raw", "line", "value"):
                        if item.get(alt_k):
                            for line in str(item[alt_k]).splitlines():
                                if line.strip():
                                    candidates.append(line.strip())
            else:
                for line in str(item or "").splitlines():
                    if line.strip():
                        candidates.append(line.strip())
    elif isinstance(raw_data, str):
        for line in raw_data.splitlines():
            if line.strip():
                candidates.append(line.strip())

    pairs: list[tuple[str, str]] = []
    formatted_lines: list[str] = []
    seen = set()

    for raw_line in candidates:
        t = raw_line.strip()
        if not t:
            continue
        if "\t" in t:
            t = re.sub(r"\t+", "|", t)
        if "|" in t:
            parts = t.split("|")
            # Trường hợp chuỗi dạng email:pass|https://check... -> tách tiếp cột đầu bằng ':'
            if (
                parts
                and ":" in parts[0]
                and not re.match(r"^https?://", parts[0], re.I)
                and "@" in parts[0].split(":", 1)[0]
            ):
                p_em, p_pw = parts[0].split(":", 1)
                parts = [p_em, p_pw, *parts[1:]]
        elif ";" in t:
            parts = t.split(";")
        elif ":" in t and not re.match(r"^https?://", t, re.I):
            parts = t.split(":", 1)
        else:
            continue

        if len(parts) < 2:
            continue
        email = parts[0].strip()
        pw = parts[1].strip()
        # Nếu cột mật khẩu vô tình dính link ở cuối (dạng "matkhau https://...") thì cắt bỏ link
        pw = re.sub(r"\s+https?://\S+$", "", pw, flags=re.I).strip()
        if not email or not pw:
            continue
        # Bỏ qua nếu email không hợp lệ hoặc mật khẩu bị dính thành URL
        if not EMAIL_STRICT_RE.match(email) or re.match(r"^https?://", pw, re.I):
            continue

        key = email.lower()
        if key in seen:
            continue
        seen.add(key)
        pairs.append((email, pw))
        formatted_lines.append(f"{email}|{pw}")

    return pairs, formatted_lines


def get_profile(api_key: str, base_url: str = BASE_URL) -> dict:
    key = str(api_key or "").strip()
    if not key:
        raise GmailvipApiError("Vui lòng nhập API Key.")
    qs = urllib.parse.urlencode({"api_key": key})
    res = _request_json(f"{base_url.rstrip('/')}/api/profile.php?{qs}")
    data = res.get("data") or {}
    return {
        "username": str(data.get("username") or "").strip(),
        "money": _to_number(data.get("money"), 0),
        "money_raw": str(data.get("money") or "0").strip(),
        "msg": str(res.get("msg") or "").strip(),
    }


def get_products(api_key: str, base_url: str = BASE_URL) -> list[dict]:
    key = str(api_key or "").strip()
    if not key:
        raise GmailvipApiError("Vui lòng nhập API Key.")
    qs = urllib.parse.urlencode({"api_key": key})
    res = _request_json(f"{base_url.rstrip('/')}/api/products.php?{qs}")
    raw_cats = res.get("categories") or []
    categories = []
    for c in raw_cats:
        if not isinstance(c, dict):
            continue
        prods = []
        for p in c.get("products") or []:
            if not isinstance(p, dict):
                continue
            prods.append(
                {
                    "id": str(p.get("id") or "").strip(),
                    "name": str(p.get("name") or "").strip(),
                    "price": _to_number(p.get("price"), 0),
                    "amount": _to_int(p.get("amount"), 0),
                    "min": max(1, _to_int(p.get("min"), 1)),
                    "max": max(1, _to_int(p.get("max"), 1000000)),
                    "description": str(p.get("description") or "").strip(),
                }
            )
        categories.append(
            {
                "id": str(c.get("id") or "").strip(),
                "parent_id": _to_int(c.get("parent_id"), 0),
                "name": str(c.get("name") or "").strip(),
                "products": prods,
            }
        )
    return categories


def get_product_detail(api_key: str, product_id: str | int, base_url: str = BASE_URL) -> dict | None:
    key = str(api_key or "").strip()
    pid = str(product_id or "").strip()
    if not key or not pid:
        raise GmailvipApiError("Thiếu API Key hoặc ID sản phẩm.")
    qs = urllib.parse.urlencode({"api_key": key, "product": pid})
    res = _request_json(f"{base_url.rstrip('/')}/api/product.php?{qs}")
    items = res.get("product") or []
    if isinstance(items, list) and items:
        p = items[0]
        return {
            "id": str(p.get("id") or "").strip(),
            "name": str(p.get("name") or "").strip(),
            "price": _to_number(p.get("price"), 0),
            "amount": _to_int(p.get("amount"), 0),
            "min": max(1, _to_int(p.get("min"), 1)),
            "max": max(1, _to_int(p.get("max"), 1000000)),
            "description": str(p.get("description") or "").strip(),
        }
    return None


def get_order_detail(api_key: str, trans_id: str, base_url: str = BASE_URL) -> dict:
    key = str(api_key or "").strip()
    oid = str(trans_id or "").strip()
    if not key or not oid:
        raise GmailvipApiError("Thiếu API Key hoặc mã đơn hàng.")
    qs = urllib.parse.urlencode({"api_key": key, "order": oid})
    return _request_json(f"{base_url.rstrip('/')}/api/order.php?{qs}")


def _extract_order_lines_from_html(html_text: str) -> tuple[list[tuple[str, str]], list[str]]:
    """Trích xuất danh sách `email|password` từ trang chi tiết đơn hàng HTML."""
    chunks: list[str] = []
    for tag in ("textarea", "pre", "code"):
        for m in re.finditer(rf"<{tag}\b[^>]*>(.*?)</{tag}>", str(html_text or ""), re.I | re.S):
            chunks.append(html.unescape(m.group(1)))
    pairs, lines = extract_email_password_lines(chunks)
    if lines:
        return pairs, lines
    plain = html.unescape(re.sub(r"<[^>]+>", "\n", str(html_text or "")))
    return extract_email_password_lines(plain)


def _finalize_buy_response(
    res: dict,
    *,
    api_key: str = "",
    base_url: str = BASE_URL,
    web_session: requests.Session | None = None,
    buy_mode: str = BUY_MODE_API,
) -> dict:
    """Chuẩn hóa kết quả mua hàng và fallback lấy danh sách acc từ order nếu chưa trả ngay."""
    raw_items = res.get("data") or []
    pairs, lines = extract_email_password_lines(raw_items)
    trans_id = str(res.get("trans_id") or res.get("order_id") or res.get("id") or "").strip()

    if not lines and trans_id:
        for wait_sec in (1.2, 1.8):
            time.sleep(wait_sec)
            if api_key:
                try:
                    od = get_order_detail(api_key, trans_id, base_url=base_url)
                    od_data = (
                        od.get("data")
                        or (od.get("order") or {}).get("data")
                        or (od.get("order") or {}).get("accounts")
                        or od.get("accounts")
                        or od.get("result")
                        or od.get("items")
                        or []
                    )
                    p2, l2 = extract_email_password_lines(od_data)
                    if l2:
                        raw_items = od_data
                        pairs, lines = p2, l2
                        break
                except Exception:
                    pass
            if web_session is not None and not lines:
                try:
                    od_resp = web_session.get(
                        f"{base_url.rstrip('/')}/product-order/{urllib.parse.quote(trans_id)}",
                        timeout=20,
                    )
                    if od_resp.ok:
                        p2, l2 = _extract_order_lines_from_html(od_resp.text)
                        if l2:
                            raw_items = l2
                            pairs, lines = p2, l2
                            break
                except Exception:
                    pass

    return {
        "status": "success",
        "msg": str(res.get("msg") or "Tạo đơn hàng thành công!").strip(),
        "trans_id": trans_id,
        "raw_count": len(raw_items) if isinstance(raw_items, list) else len(str(raw_items or "").splitlines()),
        "accounts": pairs,
        "lines": lines,
        "buy_mode": buy_mode,
    }


def buy_product(
    api_key: str,
    product_id: str | int,
    amount: int,
    coupon: str = "",
    base_url: str = BASE_URL,
) -> dict:
    host_label = urllib.parse.urlparse(base_url).netloc or "API"
    key = str(api_key or "").strip()
    pid = str(product_id or "").strip()
    qty = _to_int(amount, 0)
    if not key:
        raise GmailvipApiError(f"Vui lòng nhập API Key {host_label}.")
    if not pid:
        raise GmailvipApiError("Vui lòng chọn sản phẩm cần mua.")
    if qty < 1:
        raise GmailvipApiError("Số lượng mua phải >= 1.")

    res = _request_json(
        f"{base_url.rstrip('/')}/api/buy_product",
        method="POST",
        fields={
            "action": "buyProduct",
            "id": pid,
            "amount": str(qty),
            "coupon": str(coupon or "").strip(),
            "api_key": key,
        },
        timeout=45,
    )
    return _finalize_buy_response(res, api_key=key, base_url=base_url, buy_mode=BUY_MODE_API)


def get_web_session_file(base_dir: str | Path, provider_id: str) -> Path:
    """Đường dẫn lưu phiên đăng nhập Web (cookies + token) cho từng nhà cung cấp mail."""
    prov = get_mail_provider(provider_id)
    return Path(base_dir) / "output" / f"mail_web_session_{prov['id']}.json"


def load_web_session(session_file: str | Path) -> dict:
    p = Path(session_file)
    try:
        data = json.loads(p.read_text(encoding="utf-8"))
        return data if isinstance(data, dict) else {}
    except Exception:
        return {}


def save_web_session(session_file: str | Path, data: dict) -> None:
    p = Path(session_file)
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text(json.dumps(data, ensure_ascii=False, indent=2), encoding="utf-8")


def clear_web_session(session_file: str | Path) -> None:
    try:
        Path(session_file).unlink(missing_ok=True)
    except Exception:
        pass


def get_web_session_summary(session_file: str | Path) -> dict:
    """Kiểm tra nhanh trên đĩa xem đã có phiên Web đã lưu hay chưa."""
    data = load_web_session(session_file)
    cookies = data.get("cookies") or []
    has_cookies = isinstance(cookies, list) and len(cookies) > 0
    return {
        "logged_in": has_cookies and bool(data.get("token")),
        "username": str(data.get("username") or "").strip(),
        "saved_at": str(data.get("saved_at") or "").strip(),
    }


def extract_web_token_from_html(html_text: str) -> str:
    """Trích xuất token người dùng từ `<input id="token">` (không lấy `csrf_token`) hoặc `openModal(...)`."""
    text = str(html_text or "")
    for pat in (
        r'<input[^>]*\bid\s*=\s*["\']token["\'][^>]*\bvalue\s*=\s*["\']([^"\']+)["\']',
        r'<input[^>]*\bvalue\s*=\s*["\']([^"\']+)["\'][^>]*\bid\s*=\s*["\']token["\']',
        r'openModal\(\s*[`\'"]([A-Za-z0-9_-]{16,})[`\'"]\s*,',
    ):
        m = re.search(pat, text, re.I)
        if m:
            tok = m.group(1).strip()
            if tok and tok != "[REDACTED]":
                return tok
    return ""


def extract_web_username_from_html(html_text: str) -> str:
    """Trích xuất tên đăng nhập trên trang `/client/profile` nếu tìm thấy."""
    text = str(html_text or "")
    for pat in (
        r'<input[^>]*\b(?:name|id)\s*=\s*["\']username["\'][^>]*\bvalue\s*=\s*["\']([^"\']+)["\']',
        r'<input[^>]*\bvalue\s*=\s*["\']([^"\']+)["\'][^>]*\b(?:name|id)\s*=\s*["\']username["\']',
        r'<i[^>]*\bfa-user\b[^>]*>\s*</i>\s*<span>\s*([^<\s][^<]{1,40})\s*</span>',
        r'<p[^>]*\btext-uppercase\b[^>]*>\s*([^<\s][^<]{1,40})\s*</p>',
        r'<input[^>]*\bvalue\s*=\s*["\']([^"\'@\s][^"\']{1,40})["\'][^>]*\breadonly\b',
    ):
        m = re.search(pat, text, re.I)
        if m and m.group(1).strip():
            val = html.unescape(m.group(1).strip())
            if "@" not in val and not re.match(r"^\d{4}-\d{2}-\d{2}", val):
                return val
    return ""


def _extract_js_alert_message(text: str) -> str:
    m = re.search(r"""alert\(\s*(['"])(.*?)\1\s*\)""", str(text or ""), re.I | re.S)
    return html.unescape(m.group(2).strip()) if m else ""


def _is_login_url(url: str) -> bool:
    path = urllib.parse.urlparse(str(url or "")).path.lower()
    return "/login" in path or path.endswith("login.php")


def _is_cloudflare_block(status_code: int, body: str) -> bool:
    if status_code not in (403, 503):
        return False
    low = str(body or "").lower()
    return any(sig in low for sig in ("just a moment", "cf-browser-verification", "attention required", "cloudflare"))


def build_requests_session_from_storage(session_data: dict, base_url: str = BASE_URL) -> requests.Session:
    """Khởi tạo `requests.Session` mang cookie và User-Agent từ phiên Playwright đã lưu."""
    sess = requests.Session()
    ua = str(session_data.get("user_agent") or "").strip() or DEFAULT_UA
    sess.headers.update({"User-Agent": ua, "Accept-Language": "vi-VN,vi;q=0.9,en-US;q=0.8,en;q=0.7"})
    host = (urllib.parse.urlparse(base_url).netloc or "").split(":", 1)[0].lower()
    for c in session_data.get("cookies") or []:
        if not isinstance(c, dict):
            continue
        name = str(c.get("name") or "")
        val = str(c.get("value") or "")
        dom = str(c.get("domain") or "").lstrip(".").lower()
        if not name:
            continue
        if dom and host and not (host == dom or host.endswith("." + dom)):
            continue
        sess.cookies.set(name, val, domain=c.get("domain") or host, path=c.get("path") or "/")
    return sess


def _fetch_web_token_with_requests(sess: requests.Session, base_url: str) -> tuple[str, str]:
    base = base_url.rstrip("/")
    r_prof = sess.get(f"{base}/client/profile", allow_redirects=True, timeout=20)
    if _is_cloudflare_block(r_prof.status_code, r_prof.text):
        raise _CloudflareChallengeError("Cloudflare chặn requests")
    if _is_login_url(r_prof.url):
        raise MailWebAuthRequiredError("Phiên đăng nhập Web đã hết hạn, vui lòng bấm 'Đăng nhập Web' lại.")

    username = extract_web_username_from_html(r_prof.text)
    tok = extract_web_token_from_html(r_prof.text)
    if tok:
        return tok, username

    for path in ("/ajaxs/client/load_products.php?keyword=1", "/"):
        r_alt = sess.get(f"{base}{path}", allow_redirects=True, timeout=20)
        if _is_cloudflare_block(r_alt.status_code, r_alt.text):
            raise _CloudflareChallengeError("Cloudflare chặn requests")
        if _is_login_url(r_alt.url):
            raise MailWebAuthRequiredError("Phiên đăng nhập Web đã hết hạn, vui lòng bấm 'Đăng nhập Web' lại.")
        tok = extract_web_token_from_html(r_alt.text)
        if tok:
            return tok, username

    raise MailWebAuthRequiredError("Không tìm thấy token phiên Web (có thể chưa đăng nhập hoặc phiên đã hết hạn).")


def _sync_requests_cookies_into_session(sess: requests.Session, session_data: dict) -> list[dict]:
    existing = {(str(c.get("name") or ""), str(c.get("domain") or "")): dict(c) for c in (session_data.get("cookies") or []) if isinstance(c, dict)}
    for ck in sess.cookies:
        key = (ck.name, ck.domain or "")
        entry = existing.get(key) or {"name": ck.name, "domain": ck.domain or "", "path": ck.path or "/"}
        entry["value"] = ck.value
        existing[key] = entry
    return list(existing.values())


def _buy_product_web_via_playwright(
    profile_dir: Path,
    base_url: str,
    pid: str,
    qty: int,
    coupon: str,
    *,
    chrome_exe: str = "",
) -> dict:
    """Fallback dùng Playwright headless khi requests bị Cloudflare JS challenge chặn."""
    from playwright.sync_api import sync_playwright

    base = base_url.rstrip("/")
    launch_kw: dict = {
        "user_data_dir": str(profile_dir),
        "headless": True,
        "args": ["--disable-blink-features=AutomationControlled"],
    }
    if chrome_exe and Path(chrome_exe).is_file():
        launch_kw["executable_path"] = chrome_exe

    with sync_playwright() as pw:
        try:
            ctx = pw.chromium.launch_persistent_context(**launch_kw)
        except Exception:
            launch_kw.pop("executable_path", None)
            ctx = pw.chromium.launch_persistent_context(**launch_kw)
        try:
            r_prof = ctx.request.get(f"{base}/client/profile", timeout=20000)
            if _is_login_url(r_prof.url):
                raise MailWebAuthRequiredError("Phiên đăng nhập Web đã hết hạn, vui lòng bấm 'Đăng nhập Web' lại.")
            prof_html = r_prof.text()
            tok = extract_web_token_from_html(prof_html)
            if not tok:
                r_alt = ctx.request.get(f"{base}/ajaxs/client/load_products.php?keyword=1", timeout=20000)
                tok = extract_web_token_from_html(r_alt.text())
            if not tok:
                raise MailWebAuthRequiredError("Không lấy được token phiên Web trong trình duyệt, vui lòng đăng nhập lại.")

            r_buy = ctx.request.post(
                f"{base}/ajaxs/client/product.php",
                form={
                    "action": "buyProduct",
                    "id": pid,
                    "amount": str(qty),
                    "coupon": coupon,
                    "token": tok,
                },
                headers={
                    "Origin": base,
                    "Referer": f"{base}/",
                    "X-Requested-With": "XMLHttpRequest",
                    "Accept": "application/json, text/javascript, */*; q=0.01",
                },
                timeout=45000,
            )
            try:
                parsed = r_buy.json()
            except Exception as exc:
                raise GmailvipApiError(f"Phản hồi Web không phải JSON (HTTP {r_buy.status}): {r_buy.text()[:180]}") from exc
            if not isinstance(parsed, dict):
                raise GmailvipApiError("Cấu trúc phản hồi mua hàng Web không hợp lệ.")
            if str(parsed.get("status") or "").strip().lower() != "success":
                msg = str(parsed.get("msg") or parsed.get("message") or "Mua hàng thất bại").strip()
                if "đăng nhập" in msg.lower():
                    raise MailWebAuthRequiredError(msg)
                raise MailServerRejectedError(msg)
            return parsed
        finally:
            try:
                ctx.close()
            except Exception:
                pass


def buy_product_web(
    session_file: str | Path,
    product_id: str | int,
    amount: int,
    coupon: str = "",
    base_url: str = BASE_URL,
    *,
    api_key: str = "",
    profile_dir: str | Path | None = None,
    chrome_exe: str = "",
) -> dict:
    """
    Mua mail bằng phiên Web (`POST /ajaxs/client/product.php`), giống thao tác bấm `MUA NGAY` trên website.
    """
    host_label = urllib.parse.urlparse(base_url).netloc or "Web"
    pid = str(product_id or "").strip()
    qty = _to_int(amount, 0)
    clean_coupon = str(coupon or "").strip()
    if not pid:
        raise GmailvipApiError("Vui lòng chọn sản phẩm cần mua.")
    if qty < 1:
        raise GmailvipApiError("Số lượng mua phải >= 1.")

    sess_data = load_web_session(session_file)
    if not sess_data or not sess_data.get("cookies"):
        raise MailWebAuthRequiredError(f"Chưa đăng nhập phiên Web {host_label}. Hãy bấm '🌐 Đăng nhập Web' 1 lần.")

    base = base_url.rstrip("/")
    sess = build_requests_session_from_storage(sess_data, base_url=base)
    pdir = Path(profile_dir) if profile_dir else None

    try:
        web_token, username = _fetch_web_token_with_requests(sess, base)
        sess_data["token"] = web_token
        if username:
            sess_data["username"] = username
        sess_data["cookies"] = _sync_requests_cookies_into_session(sess, sess_data)
        save_web_session(session_file, sess_data)

        resp = sess.post(
            f"{base}/ajaxs/client/product.php",
            data={
                "action": "buyProduct",
                "id": pid,
                "amount": str(qty),
                "coupon": clean_coupon,
                "token": web_token,
            },
            headers={
                "Origin": base,
                "Referer": f"{base}/",
                "X-Requested-With": "XMLHttpRequest",
                "Accept": "application/json, text/javascript, */*; q=0.01",
            },
            timeout=45,
        )
        if _is_cloudflare_block(resp.status_code, resp.text):
            raise _CloudflareChallengeError("Cloudflare chặn ajaxs/client/product.php")
        try:
            parsed = resp.json()
        except Exception as exc:
            alert_msg = _extract_js_alert_message(resp.text)
            if alert_msg:
                raise MailServerRejectedError(alert_msg) from exc
            snippet = resp.text[:180].replace("\n", " ")
            raise GmailvipApiError(f"Phản hồi Web không phải JSON hợp lệ (HTTP {resp.status_code}): {snippet}") from exc

        if not isinstance(parsed, dict):
            raise GmailvipApiError("Cấu trúc phản hồi mua hàng Web không hợp lệ.")
        if str(parsed.get("status") or "").strip().lower() != "success":
            msg = str(parsed.get("msg") or parsed.get("message") or "Mua hàng thất bại").strip()
            if "đăng nhập" in msg.lower():
                raise MailWebAuthRequiredError(msg)
            raise MailServerRejectedError(msg)
        return _finalize_buy_response(
            parsed,
            api_key=api_key,
            base_url=base,
            web_session=sess,
            buy_mode=BUY_MODE_WEB,
        )
    except _CloudflareChallengeError:
        if pdir and pdir.exists():
            parsed = _buy_product_web_via_playwright(pdir, base, pid, qty, clean_coupon, chrome_exe=chrome_exe)
            return _finalize_buy_response(parsed, api_key=api_key, base_url=base, buy_mode=BUY_MODE_WEB)
        raise MailWebAuthRequiredError(f"{host_label} yêu cầu xác minh trình duyệt (Cloudflare). Hãy bấm '🌐 Đăng nhập Web' lại.")
    except requests.RequestException as exc:
        raise GmailvipApiError(f"Lỗi mạng khi gọi {host_label} (Phiên Web): {exc}") from exc


def _is_account_or_qty_error(msg: str) -> bool:
    low = str(msg or "").lower()
    return any(k in low for k in ("số dư", "không đủ tiền", "số lượng", "tối thiểu", "tối đa", "hết hàng", "mã giảm giá", "coupon"))


def buy_product_smart(
    *,
    prefer_mode: str = BUY_MODE_API,
    session_file: str | Path,
    api_key: str = "",
    product_id: str | int,
    amount: int,
    coupon: str = "",
    base_url: str = BASE_URL,
    profile_dir: str | Path | None = None,
    chrome_exe: str = "",
) -> dict:
    """
    Mua mail theo chế độ ưu tiên (`web` hoặc `api`), chỉ tự thử kênh còn lại khi kênh đầu
    bị server từ chối rõ ràng bằng `MailServerRejectedError` (không bao giờ thử lại khi timeout).
    """
    mode = normalize_buy_mode(prefer_mode)
    clean_key = str(api_key or "").strip()

    if mode == BUY_MODE_WEB:
        try:
            return buy_product_web(
                session_file,
                product_id,
                amount,
                coupon=coupon,
                base_url=base_url,
                api_key=clean_key,
                profile_dir=profile_dir,
                chrome_exe=chrome_exe,
            )
        except MailServerRejectedError as web_err:
            if not clean_key or _is_account_or_qty_error(str(web_err)):
                raise
            try:
                return buy_product(clean_key, product_id, amount, coupon=coupon, base_url=base_url)
            except GmailvipApiError as api_err:
                raise GmailvipApiError(f"Phiên Web: {web_err} | API Key: {api_err}") from api_err

    try:
        return buy_product(clean_key, product_id, amount, coupon=coupon, base_url=base_url)
    except MailServerRejectedError as api_err:
        if _is_account_or_qty_error(str(api_err)) or not get_web_session_summary(session_file)["logged_in"]:
            raise
        try:
            return buy_product_web(
                session_file,
                product_id,
                amount,
                coupon=coupon,
                base_url=base_url,
                api_key=clean_key,
                profile_dir=profile_dir,
                chrome_exe=chrome_exe,
            )
        except GmailvipApiError as web_err:
            raise GmailvipApiError(f"API Key: {api_err} | Phiên Web: {web_err}") from web_err


def login_web_session_interactive(
    provider_id: str,
    session_file: str | Path,
    profile_dir: str | Path,
    *,
    base_url: str = BASE_URL,
    chrome_exe: str = "",
    force_relogin: bool = False,
    timeout_sec: int = 240,
    cancel_event=None,
) -> dict:
    """
    Mở trình duyệt Chrome thật (Playwright persistent profile) để người dùng tự đăng nhập Web Shop 1 lần,
    rồi lưu cookies + user_agent + token xuống `session_file`.
    """
    from playwright.sync_api import sync_playwright

    prov = get_mail_provider(provider_id)
    base = (base_url or prov["base_url"]).rstrip("/")
    pdir = Path(profile_dir)
    pdir.mkdir(parents=True, exist_ok=True)
    if force_relogin:
        clear_web_session(session_file)

    launch_kw: dict = {
        "user_data_dir": str(pdir),
        "headless": False,
        "viewport": None,
        "args": ["--disable-blink-features=AutomationControlled"],
    }
    if chrome_exe and Path(chrome_exe).is_file():
        launch_kw["executable_path"] = chrome_exe

    with sync_playwright() as pw:
        try:
            ctx = pw.chromium.launch_persistent_context(**launch_kw)
        except Exception:
            launch_kw.pop("executable_path", None)
            ctx = pw.chromium.launch_persistent_context(**launch_kw)

        try:
            if force_relogin:
                try:
                    ctx.clear_cookies()
                except Exception:
                    pass
            page = ctx.pages[0] if ctx.pages else ctx.new_page()
            start_url = f"{base}/client/login" if force_relogin else f"{base}/client/profile"
            page.goto(start_url, wait_until="domcontentloaded", timeout=30000)

            deadline = time.time() + max(30, int(timeout_sec or 240))
            while time.time() < deadline:
                if cancel_event is not None and cancel_event.is_set():
                    raise GmailvipApiError("Đã huỷ thao tác đăng nhập Web.")
                if page.is_closed():
                    raise GmailvipApiError("Bạn đã đóng cửa sổ trình duyệt trước khi đăng nhập xong.")

                cur_url = str(page.url or "")
                if cur_url.startswith(base) and not _is_login_url(cur_url):
                    tok = ""
                    username = ""
                    try:
                        cur_html = page.content()
                        tok = extract_web_token_from_html(cur_html)
                        username = extract_web_username_from_html(cur_html)
                    except Exception:
                        pass

                    if not tok or not username:
                        try:
                            r_prof = ctx.request.get(f"{base}/client/profile", timeout=10000)
                            if r_prof.ok and not _is_login_url(r_prof.url):
                                prof_html = r_prof.text()
                                tok = tok or extract_web_token_from_html(prof_html)
                                username = username or extract_web_username_from_html(prof_html)
                        except Exception:
                            pass

                    if not tok:
                        try:
                            r_alt = ctx.request.get(f"{base}/ajaxs/client/load_products.php?keyword=1", timeout=10000)
                            if r_alt.ok:
                                tok = extract_web_token_from_html(r_alt.text())
                        except Exception:
                            pass

                    if tok:
                        storage = ctx.storage_state()
                        try:
                            ua = str(page.evaluate("() => navigator.userAgent") or "").strip() or DEFAULT_UA
                        except Exception:
                            ua = DEFAULT_UA
                        saved = {
                            "provider": prov["id"],
                            "base_url": base,
                            "username": username,
                            "token": tok,
                            "user_agent": ua,
                            "saved_at": time.strftime("%Y-%m-%d %H:%M:%S"),
                            "cookies": storage.get("cookies") or [],
                        }
                        save_web_session(session_file, saved)
                        return {
                            "logged_in": True,
                            "provider": prov["id"],
                            "username": username,
                            "token": tok,
                            "session_file": str(session_file),
                        }

                try:
                    page.wait_for_timeout(800)
                except Exception:
                    raise GmailvipApiError("Bạn đã đóng cửa sổ trình duyệt trước khi đăng nhập xong.")

            raise GmailvipApiError(f"Hết thời gian chờ đăng nhập Web {prov['label']} ({timeout_sec}s).")
        finally:
            try:
                ctx.close()
            except Exception:
                pass
