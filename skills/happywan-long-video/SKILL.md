---
name: happywan-long-video
description: Quy trình riêng cho HappyWan khi prompt video từ 20s trở lên (20s–30s): dùng model HappyWan (không dùng Wan 3.0), chia 2 cảnh bằng nhau (20s → 10s+10s; 25s hoặc >25s → rút gọn prompt để mỗi acc làm 12s+12s), chạy Acc 1 cho Phần 1, trích frame rõ mặt nhân vật đưa vào input[type=file][multiple] của Omni reference trên Acc 2 kèm @Image1..@ImageN trong prompt, tải đúng taskId, xóa logo HappyWan từng clip rồi ghép.
---

# HappyWan Long Video (≥20s) — Quy Trình Chia 2 Acc & Model HappyWan

Áp dụng skill này bất cứ khi nào cần tạo video **từ 20 giây trở lên** (`20s`, `25s`, `30s`) trên **HappyWan**:
- **Model bắt buộc:** **`HappyWan`** (model flagship mặc định trên HappyWan — **KHÔNG** dùng `Wan 3.0` cho video ≥20s), độ phân giải **`480P`**, chế độ **`Omni reference`**.
- **Quy tắc chia thời lượng mỗi acc:**
  - Video **`20s`**: mỗi acc làm **`10s`** (`10s + 10s`).
  - Video **`25s`**: mỗi acc làm **`12s`** (`12s + 12s`).
  - Video **`> 25s`** (`30s`): rút gọn nhịp prompt lại để mỗi acc vẫn làm **`12s`** (`12s + 12s`).

## 1. Tự Nhận Diện & Chia Prompt (>15s → 2 Cảnh ≤15s)

Khi prompt đầu vào có tổng thời lượng > 15s (ví dụ `30 seconds`):
1. **Giữ nguyên phần khóa thế giới & nhân vật** cho cả 2 prompt:
   - `A. PROJECT SPECIFICATION & TECHNICAL FORMAT` (chỉnh `Target duration` của mỗi clip về `15 seconds`).
   - `B. ENVIRONMENT, CONTINUITY & CHARACTER INVENTORY` (giữ nguyên toàn bộ mô tả bối cảnh, props, trang phục).
   - `D. FACIAL IDENTITY, SKIN TONE & CONTINUITY`.
   - `E. AUDIO & SOUND DESIGN` (chỉ giữ phần âm thanh/thoại thuộc nửa tương ứng).
   - `F. STRICT GENERATION RULES`.
2. **Chọn điểm cắt tự nhiên quanh mốc 15s:**
   - **Ưu tiên cắt tại ranh giới chuyển cảnh (hard cut)** hoặc ngay sau khi kết thúc một câu thoại / một động tác dứt khoát.
   - **Tuyệt đối không cắt** giữa câu thoại đang nói hoặc giữa một cú đánh/va chạm đang diễn ra.
3. **Tạo 2 prompt con:**
   - **Prompt Phần 1 (`00:00 – 00:15`):**
     - Chỉ chứa các beat từ `00:00` đến điểm cắt (~`00:15`).
     - **BỎ CTA overlay cuối** (chỉ giữ live ending sạch để nối sang Phần 2).
   - **Prompt Phần 2 (`00:15 – 00:30`, đánh lại mốc `00:00 – 00:15`):**
     - Đánh lại toàn bộ timecode từ `00:00` đến `00:15` cho clip 2.
     - Thêm chỉ dẫn tham chiếu `@` tới ảnh nhân vật/khung hình từ Phần 1 (nếu up ảnh vào Omni reference).
     - Giữ **CTA overlay cuối** ở 2 giây cuối của Phần 2.

## 2. Chạy Acc 1 (Phần 1 — 15s Đầu)

1. Dùng Acc 1 trên HappyWan (chế độ **Omni reference**, model **Wan 3.0**, **480P**, tỷ lệ theo prompt, thời lượng `15s`).
2. Bắt đúng `taskId` từ `POST https://api-gateway.aorizon.com/api/v2/tasks` và lấy URL `.mp4` khớp đúng `taskId` từ `gw.happyhorse.com/api/workspace/latest/tasks` (tuyệt đối không quét `<video>` chung trên DOM).
3. Tải file gốc về rồi chạy `inpaint_logo.py` xóa watermark `HappyWan` ở góc dưới phải → thu được `part1_nologo.mp4`.

## 3. Trích Frame Tham Chiếu Từ Phần 1

Dùng `ffmpeg` trích ảnh từ `part1_nologo.mp4` để khóa đồng bộ sang Acc 2:
1. **Frame cuối cùng** (nếu nối tiếp liên tục bối cảnh/tư thế):
   ```powershell
   ffmpeg -y -sseof -0.1 -i part1_nologo.mp4 -vframes 1 ref_last_frame.png
   ```
2. **1–2 frame rõ mặt các nhân vật chính** ở Phần 1 (bắt buộc nếu frame cuối quay lưng hoặc thiếu nhân vật sẽ xuất hiện ở Phần 2):
   ```powershell
   ffmpeg -y -ss <giây_rõ_mặt> -i part1_nologo.mp4 -vframes 1 ref_chars.png
   ```

## 4. Chạy Acc 2 (Phần 2 — 15s Sau, Đồng Bộ Nhân Vật)

1. Mở HappyWan bằng **Acc 2** (chọn chế độ **Omni reference**, **Wan 3.0**, **480P**, cùng tỷ lệ và thời lượng `15s`).
2. Upload `ref_last_frame.png` và `ref_chars.png` vào ô **Upload materials** (Omni reference hỗ trợ tới 50 ảnh).
3. **BẮT BUỘC gắn thẻ `@` trong Prompt Phần 2** (gõ `@` hoặc kiểm tra tên thẻ hiển thị dưới/trên ảnh đã upload như `@image1`, `@image2`... để trỏ chính xác từng nhân vật/khung hình vào prompt Phần 2 — nếu chỉ upload mà không `@` thì model sẽ không map đúng mặt).
4. Điền **Prompt Phần 2**, bấm Generate, bắt đúng `taskId`, tải về và chạy `inpaint_logo.py` → thu được `part2_nologo.mp4`.

## 5. Ghép 2 Clip Thành Video Hoàn Chỉnh (30s)

- **Trường hợp 1 (Cắt tại hard cut, không trùng frame):** Ghép nhanh bằng `ffmpeg` concat (không re-encode, mất < 1 giây):
  ```powershell
  ffmpeg -y -f concat -safe 0 -i list.txt -c copy final_30s.mp4
  ```
- **Trường hợp 2 (Nối cùng góc máy từ frame cuối):** Cắt bỏ 1 frame đầu bị trùng của `part2_nologo.mp4` (`trim=start_frame=1`) rồi ghép và encode `libx264 -preset veryfast -crf 18` để chuyển cảnh mượt mà.
