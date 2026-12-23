---
name: minimax-h3-long-video
description: Quy trình riêng cho MiniMax H3 trên fal.ai khi prompt video dài hơn 15 giây (20s–30s): chia prompt thành 2 phần ≤15s, chủ động đẩy 0.5–1 giây cuối của Phần 1 thành medium-wide / two-shot lấy đủ các nhân vật cần dùng cho Phần 2, chạy Acc 1 bằng H3 Max Text to Video, trích frame cuối (hoặc frame gần cuối đủ mặt) đưa vào H3 Max Image to Video của Acc 2 rồi ghép thành video hoàn chỉnh. Chỉ áp dụng cho MiniMax H3 (không áp dụng cho HappyWan).
---

# MiniMax H3 Long Video (>15s) — Quy Trình Nối 2 Acc Trên fal.ai

Áp dụng skill này **chỉ cho MiniMax H3 trên fal.ai** khi cần tạo video dài hơn 15 giây (ví dụ `20s`–`30s`) mà mỗi lượt/acc chỉ chạy tối đa `15s` (và `H3 Max Turbo Reference to Video` bị giới hạn `5s` nên bắt buộc dùng `H3 Max Image to Video` cho Phần 2).

## 1. Chia Prompt (>15s → Phần 1 & Phần 2)

1. **Giữ nguyên các phần khóa bối cảnh, nhân vật, trang phục, ánh sáng và quy tắc (`A, B, D, E, F`)** cho cả 2 phần.
2. **Phần 1 (`00:00 – 00:15` — dùng `H3 Max Text to Video`):**
   - Chứa các beat nửa đầu, **BỎ CTA overlay cuối**.
   - **QUY TẮC BẮT BUỘC ở 0.5–1 giây cuối (`00:14 – 00:15`):** Chủ động đẩy 0.5–1 giây cuối của Phần 1 thành một shot **`medium-wide` hoặc `two-shot` rõ mặt** (lấy đủ tất cả các nhân vật chính sẽ xuất hiện ở Phần 2 cùng trang phục và bối cảnh), tránh kết thúc bằng cảnh quay lưng hoặc góc khuất mặt.
3. **Phần 2 (`00:15 – 00:30`, đánh lại mốc `00:00 – 00:15` — dùng `H3 Max Image to Video`):**
   - Mô tả hành động mở đầu **nối tiếp trực tiếp** từ tư thế/bố cục của khung hình cuối Phần 1.
   - Đánh lại timecode từ `00:00` đến `00:15` và giữ **CTA overlay cuối** ở 2 giây cuối của Phần 2.

## 2. Chạy Acc 1 (`H3 Max Text to Video`)

1. Chọn model **`H3 Max Text to Video`**, điền **Prompt Phần 1**, chạy và tải `part1.mp4` về (fal.ai không có watermark, không cần xóa logo).

## 3. Trích Frame Làm First Frame Cho Phần 2

1. Trích **frame cuối cùng** của Phần 1:
   ```powershell
   ffmpeg -y -sseof -0.1 -i part1.mp4 -vframes 1 ref_last.png
   ```
2. **Fallback nếu frame cuối vẫn thiếu nhân vật:** Quét lùi lại khoảng `12s – 14.5s` của `part1.mp4` để lấy **frame gần cuối nhất có đủ mặt các nhân vật chính** làm `ref_last.png`, đồng thời ghi nhớ mốc giây cắt đó (`cut_sec`) để cắt bỏ phần đuôi thừa của `part1.mp4` khi ghép.

## 4. Chạy Acc 2 (`H3 Max Image to Video`)

1. Đổi model sang **`H3 Max Image to Video`** (không dùng `Turbo Reference` vì chỉ hỗ trợ 5s).
2. Upload `ref_last.png` làm khung hình đầu (First Frame), điền **Prompt Phần 2**, chạy và tải `part2.mp4` về.

## 5. Ghép 2 Clip Thành Video Hoàn Chỉnh

- Cắt bỏ 1 frame đầu bị trùng ở `part2.mp4` (`trim=start_frame=1`) và (nếu có fallback lùi frame) cắt bỏ phần đuôi thừa sau `cut_sec` của `part1.mp4`, sau đó ghép bằng `ffmpeg` (`libx264 -preset veryfast -crf 18`, audio `aac`) thành video 28–30s liền mạch.
