# fal — Request thật khi BẤM NÚT tạo video (Agent)

Bắt trực tiếp từ trình duyệt (CDP) trên profile baker. Đây là tất cả những gì web gửi cho fal.

## Request
```
POST https://fal.ai/api/agent-v2/chat
```

## Headers (trình duyệt gửi)
```
content-type:        application/json
accept:              */*
Referer:             https://fal.ai/agent/<chatId>
User-Agent:          Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/159.0.0.0 Safari/537.36
sec-ch-ua:           "Google Chrome";v="159", "Not/A)Brand";v="8", "Chromium";v="159"
sec-ch-ua-mobile:    ?0
sec-ch-ua-platform:  "Windows"
x-method:            POST
x-path:              /api/agent-v2/chat
x-is-human:          <TOKEN CHỐNG BOT — xem bên dưới>
Cookie:              <29 cookie, trình duyệt tự gắn — xem bên dưới>
```

## x-is-human — token chống bot (ĐÂY là thứ request thuần thiếu)
Do JS phía client của fal sinh ra, cấu trúc:
```json
{
  "b": 0,
  "v": 0.15255639794877413,
  "e": "eyJhbGciOiJkaXIiLCJlbmMiOiJBMjU2R0NNIn0..<JWE mã hoá A256GCM, rất dài>",
  "s": "<chữ ký base64, ~344 ký tự>",
  "d": 0,
  "vr": "3"
}
```
- `e` = một **JWE** (JSON Web Encryption, `alg: dir`, `enc: A256GCM`) — token "chứng minh là người thật" đã mã hoá.
- `s` = chữ ký.
- Token **dùng một lần / ngắn hạn**, gắn với phiên + request. Không replay lại được.
- Sinh token này cần chạy SDK chống bot của fal trong trình duyệt. **Giả/forge nó = vượt qua phát hiện bot** → không làm.

→ Request HTTP thuần (reqwest) không có `x-is-human` nên fal trả `403 FREE_RUN_CAPTCHA_REQUIRED`.
→ Request in-page (trong Chrome thật) có đủ ngữ cảnh nên được `202`.

## Cookie (29 mục, trình duyệt tự gắn)
Quan trọng nhất:
```
wos-session      ← phiên đăng nhập WorkOS (httpOnly) — xác thực
__Host-csrf      ← token CSRF
__fal_signed_in, __fal_has_account, ajs_user_id, ...
```
(Đầy đủ đã lưu ở `profiles/<profile>/fal_cookies.txt` sau khi chạy `fal-cookies`.)

## Payload (body JSON)
```json
{
  "generationSettings": {
    "version": 1, "revision": 0, "groups": {}, "preferences": {}, "preferredModels": {},
    "defaults": { "preferences": {}, "preferredModels": {} },
    "reviewBeforeGenerating": false
  },
  "generationSettingsOverrides": { "groups": {} },
  "initialGenerationSettings": { /* giống generationSettings */ },
  "chatId": "<XID 20 ký tự, bảng 0-9a-v>",
  "experience": "agent",
  "turnId": "<XID 20 ký tự>",
  "qlane": "user",
  "messages": [
    { "role": "user", "content": "Create a 5-second video: ... (prompt)" }
  ]
}
```
- `chatId`, `turnId`: client tự sinh, phải là **XID hợp lệ** (20 ký tự base32hex `0123456789abcdefghijklmnopqrstuv`, không có w/x/y/z).
- Agent tự chọn model: prompt nêu rõ "video 5 giây" → chọn **H3 Max Text to Video** (free).

## Response & lấy video
- `202` → `{ "turnId", "chatId", "status": "running", "userMessageId", "assistantMessageId" }`
- Poll (GET, kèm Cookie):
  - `GET /api/agent-v2/turns/<turnId>/stream` (SSE tiến trình)
  - `GET /api/trpc/chat.getMediaPage?batch=1&input=<encoded {"0":{"json":{"chatId":"...","limit":48}}}>`
    → khi xong, text có URL dạng `https://v3b.fal.media/files/b/<hash>/<id>_minimax-h3.mp4`

## Kết luận
Khác biệt giữa "bấm nút" và "HTTP thuần" = header **`x-is-human`** (token chống bot) + dấu vân tay trình duyệt (TLS/sec-ch-ua). Đây là cơ chế fal cố ý dùng để chặn gọi tự động lượt free. Muốn gọi bằng máy hợp lệ → dùng **API trả phí `queue.fal.run` + `FAL_KEY`** (không cần các thứ này).
