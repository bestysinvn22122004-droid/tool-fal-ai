# fal.ai Agent — API nội bộ (free) : kết quả soi + đánh giá

> Mục tiêu: gọi tự động "như bấm nút" để xài lượt **video free** của H3 Max.
> Đã bắt traffic thật khi tạo 2 video free (mèo + chó) bằng H3 Max Text to Video.

## Luồng API nội bộ (đã xác nhận)
1. **Gửi yêu cầu:** `POST https://fal.ai/api/agent-v2/chat` → `202 Accepted`
   (body chứa chatId + prompt + model đã chọn; **chưa bắt được body chính xác** vì hết lượt free để chạy lại với fetch-intercept)
2. **Nhận kết quả (stream):** `GET https://fal.ai/api/agent-v2/turns/<turnId>/stream` (SSE)
   - kèm `GET /api/agent-v2/chats/<chatId>/turn-events`
3. **Poll / lấy media:** `GET /api/trpc/chat.getGenerationSummary`, `chat.getMediaPage`, `chat.getMediaByIds` (tRPC, `batch=1`)
4. Model H3 Max thật vẫn do **server fal gọi `queue.fal.run` phía sau** (không lộ ra client).

## Xác thực (đây là điểm chặn)
- **Cookie phiên = httpOnly** (WorkOS: `wos-auth-method`, `__fal_signed_in`…). **JavaScript/script KHÔNG đọc được** cookie phiên này — chỉ trình duyệt tự gắn.
- Thêm **CSRF**: cookie `__Host-csrf` phải khớp header CSRF trong request.

## ⟹ Đánh giá: script headless "sạch" KHÔNG khả thi ổn định
Để chạy ngoài trình duyệt, script cần:
1. **Export thủ công toàn bộ cookie** (gồm cookie phiên httpOnly) từ DevTools → Application → Cookies. Script không tự lấy được.
2. Gửi kèm **CSRF token** đúng.
3. Dựng lại **body `/api/agent-v2/chat`** + đọc **SSE stream**.

Nhược điểm:
- Cookie phiên **hết hạn** → phải export lại tay thường xuyên → không "tự động" thật sự.
- API nội bộ **không công bố**, fal đổi lúc nào cũng gãy.
- [Inference] Dùng script lách lượt free dễ **vi phạm điều khoản** → rủi ro khoá acc.

## ✅ Khuyến nghị: "tự động như bấm" = tự động hoá TRÌNH DUYỆT
Giải pháp thực tế cho đúng mục tiêu (xài free, tự động):
- Dùng Chrome thật đã đăng nhập (cookie httpOnly do Chrome tự lo — hết vấn đề auth).
- Code chỉ việc: mở fal Agent → chọn H3 Max (menu camera) → điền prompt → bấm gửi → đọc video.
- Giống hệt tool HappyWan đã làm. Ổn định, không phải export cookie, không lách gì — chỉ bấm hộ.
- Vẫn bị giới hạn **2 video/ngày** (giới hạn ở tài khoản).

## Nếu muốn thật sự headless + không giới hạn
Dùng **API công khai** `POST https://queue.fal.run/minimax/h3-max/text-to-video` + `FAL_KEY` (xem `falai_h3max_t2v_api.md`) — nhưng **tính phí**.
