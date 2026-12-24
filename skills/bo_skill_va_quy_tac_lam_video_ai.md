# BỘ SKILL & QUY TẮC LÀM VIDEO AI (FACEBOOK REEL → HAPPYWAN & FAL.AI MINIMAX H3)

> Tài liệu đóng gói toàn bộ quy trình, skill và quy tắc vận hành thực tế để chuyển đổi link Facebook Reel thành video Realistic Live-Action (9:16) trên **HappyWan** và **fal.ai (MiniMax H3)**, kèm cập nhật bảng theo dõi Excel.

---

## PHẦN 1: TỔNG QUAN QUY TRÌNH & QUY TẮC BẮT BUỘC

1. **Tải & đọc trực tiếp video gốc:**
   - Tải Facebook Reel về bằng `yt-dlp` và kiểm tra thông số (`width`, `height`, `duration`) bằng `ffprobe`.
   - Xem trực tiếp file `.mp4` từ `00:00` đến giây cuối (không tóm tắt qua loa).
   - Làm tròn thời lượng gốc lên các mốc chuẩn: `15s`, `20s`, `25s`, `30s`.
2. **Chuẩn viết Prompt (`12,000 – 15,000` ký tự, Realistic Live-Action):**
   - Bắt buộc kiểm tra `len(prompt)` đạt **`12,000 – 15,000` ký tự** bằng cách mô tả đầy đủ 100% chi tiết thật trong video (**Zero Omission**), **CẤM** viết sáo rỗng hay bịa tình tiết:
     - **Mọi nhân vật (chính + phụ + quần chúng/nền):** tuổi, giới tính, màu da, kiểu tóc/râu, kính, trang sức (nhẫn cưới, khuyên tai, dây chuyền, đồng hồ), hình xăm, vị trí trái/giữa/phải.
     - **Mọi shot/cú cắt & chuyển động vật lý:** góc máy, hướng nhìn, động tác tay/chân, cầm nắm, đóng/mở cửa, bước đi từ đầu → diễn biến → kết thúc.
     - **Mọi dấu vết biểu cảm & cơ thể:** giọt nước mắt, đỏ mắt/mũi, giọt mồ hôi, vết bầm/máu/sẹo, vết ướt trên áo, nhíu mày, nhếch mép, run môi, thở hắt, đổi sắc mặt.
     - **Mọi đạo cụ, chữ viết/nhãn dán nhìn thấy được & bối cảnh nền:** vật cầm tay, đồ trên bàn, chữ trên giấy tờ/huy hiệu/biển hiệu/vô-lăng xe, nội thất, đèn, cửa kính, thời tiết, phản chiếu.
     - **Mọi câu thoại & âm thanh thực tế:** giữ **nguyên văn 100%** lời thoại gốc khớp người nói + tiếng thở, cười nhạo, khóc, đóng cửa, xê dịch ghế, bước chân.
   - **Đủ 6–7 phần chuẩn:** `A. PROJECT SPECIFICATION & TECHNICAL FORMAT`, `B. ENVIRONMENT, CONTINUITY & CHARACTER INVENTORY`, `C. MICRO-BEAT TIMELINE & CAMERA BLOCKING`, `D. FACIAL IDENTITY, SKIN TONE & CONTINUITY`, `E. AUDIO & SOUND DESIGN`, `F. STRICT GENERATION RULES`.
   - **Đổi màu quần áo thường ngày:** Tự động đổi **chỉ màu sắc** trang phục thường ngày (giữ nguyên kiểu dáng, chất liệu, form áo/quần). **KHÔNG đổi màu** các đồng phục/trang phục đặc thù mang tính nhận diện (cảnh sát, quân đội, bảo vệ, tù nhân, bác sĩ/y tá, thẩm phán, biker, váy cưới...).
   - **CTA cuối video:** Trong ~2 giây cuối, hiển thị chữ in hoa trắng đậm có bóng mờ ở vùng an toàn dưới-giữa: **`FULL STORY IN THE COMMENT`** đè trực tiếp lên cảnh live đang chạy. **CẤM** màn hình đen, fade-to-black, đứng hình (freeze-frame) hoặc end card rời.
   - Lưu prompt gốc tại: `E:\migoo Dũng\reel_prompts\fb_reel_<key>_<dur>s.txt`.
3. **Quy tắc chọn nền tảng & chia thời lượng:**
   - **Video `<= 12s`:** Chạy trực tiếp trên **HappyWan** (1 acc đủ credit, ưu tiên lấy acc từ `happywan_pool.py`) và/hoặc **fal.ai**.
   - **Video `15s`:** Làm cả 2 video (`M#_1.mp4`, `M#_2.mp4`) bằng **fal.ai (`H3 Max Text to Video`)**. **Mỗi acc fal.ai có `2` lượt video (`Videos: 2 left`) nên dùng 1 acc chạy đủ 2 video `15s`** (mở chat mới `https://fal.ai/agent` cho video thứ 2); acc chưa login HappyWan sẽ tự động lưu vào `happywan_pool.py` (tự xóa sau 24h nếu chưa dùng).
   - **Video `>= 20s` (`20s`, `25s`, `30s`):**
     - **Video `_1` (HappyWan):** Dùng **2 acc HappyWan**, chọn model **`HappyWan`** (KHÔNG dùng `Wan 3.0`), **`480P`**, **`9:16`**, chế độ **`Omni reference`**.
       - `20s` → chia **`10s + 10s`**.
       - `25s` hoặc `>25s` (`30s`) → rút gọn nhịp prompt để mỗi acc làm **`12s + 12s`**.
     - **Video `_2` (MiniMax H3 trên fal.ai):** Dùng **2 acc fal.ai** (`H3 Max Text to Video` `15s` cho Phần 1 → trích frame cuối → `H3 Max Image to Video` `10s` hoặc `15s` cho Phần 2).
4. **Lưu file & cập nhật Excel:**
   - Lưu thành phẩm vào `E:\Hoàng công việc\CTV 26-11\` với tên `M#_1.mp4`, `M#_2.mp4`...
   - Cập nhật file `C:\Users\admin\Downloads\danh_sach_reel_migoo.xlsx` (sheet `Danh sach Reel`), giữ **đúng thứ tự `STT`** và link Facebook Reel tương ứng.

---

## PHẦN 2: SKILL `happywan-long-video` (HAPPYWAN ≥ 20s)

- **Model bắt buộc:** **`HappyWan`** (flagship mặc định trên HappyWan — **KHÔNG** chuyển sang `Wan 3.0`), độ phân giải **`480P`**, tỷ lệ **`9:16`**, chế độ **`Omni reference`**.
- **Chia thời lượng mỗi acc:**
  - Prompt `20s`: `10s` (Acc 1) + `10s` (Acc 2).
  - Prompt `25s` hoặc `30s`: rút gọn nhịp thành **`12s` (Acc 1) + `12s` (Acc 2)**.

### Quy trình 5 bước trên HappyWan:
1. **Chia prompt thành 2 phần (`Part 1` & `Part 2`):**
   - Giữ nguyên phần khóa nhân vật/bối cảnh (`A, B, D, E, F`) cho cả 2 phần.
   - **Phần 1:** Chỉ chứa nửa đầu, **BỎ CTA overlay cuối** (kết thúc live sạch để nối tiếp).
   - **Phần 2:** Đánh lại timecode từ `00:00`, khai báo `@Image1`, `@Image2`... trỏ tới các ảnh nhân vật trích từ Phần 1, và giữ **CTA `FULL STORY IN THE COMMENT`** ở ~2 giây cuối.
2. **Chạy Acc 1 (Phần 1):**
   - Kiểm tra trạng thái đăng nhập (nếu thấy nút `Sign in`/`Log in` thì tự động login Google lại).
   - Chọn `480P`, `9:16`, điền thời lượng (`10` hoặc `12`), dán Prompt Phần 1.
   - Bấm đúng nút **`button[aria-label^="Generate video"]:visible`** (lưu ý trang có thể có 2 nút, nút `.first` bị ẩn nên phải chọn `:visible`).
   - Bắt đúng `taskId` từ API (`api-gateway.aorizon.com/api/v2/tasks` hoặc `gw.happyhorse.com/api/task` / `gw.happyhorse.com/api/workspace/<ws>/tasks`), **tuyệt đối không quét thẻ `<video>` chung trên trang** kẻo tải nhầm video mẫu.
   - Tải `.mp4` về rồi chạy `python inpaint_logo.py <raw.mp4> <clean.mp4> --pct 12` để xóa watermark `HappyWan` ở góc dưới phải → thu được `part1_nologo.mp4`.
3. **Trích frame rõ mặt nhân vật từ `part1_nologo.mp4`:**
   - Dùng `ffmpeg` cắt các frame rõ mặt từng nhân vật chính (tránh frame quay lưng hoặc bị che):
     ```powershell
     ffmpeg -y -loglevel error -ss <giây_rõ_mặt> -i part1_nologo.mp4 -vframes 1 ref_char1.png
     ```
4. **Chạy Acc 2 (Phần 2 — Đồng bộ nhân vật):**
   - Upload **tất cả** ảnh tham chiếu cùng lúc qua `input[type="file"][multiple]` (ví dụ `[ref1, ref2, ref3, ref4]`).
   - **Kiểm tra số thumbnail hiển thị trên giao diện phải bằng đúng số ảnh đã upload** trước khi bấm Generate (tránh lỗi chỉ lên được 1 ảnh hoặc chèn đè).
   - Trong Prompt Phần 2 bắt buộc gắn đúng thứ tự **`@Image1`, `@Image2`, ...** khớp thứ tự mảng ảnh upload.
   - Bắt đúng `taskId`, tải về và chạy `inpaint_logo.py --pct 12` → thu được `part2_nologo.mp4`.
5. **Ghép thành video hoàn chỉnh:**
   ```powershell
   ffmpeg -y -loglevel error -f concat -safe 0 -i list.txt -c copy final_output.mp4
   ```

---

## PHẦN 3: SKILL `minimax-h3-long-video` (MINIMAX H3 TRÊN FAL.AI > 15s)

Áp dụng **riêng cho MiniMax H3 trên fal.ai** khi video dài hơn `15s` (`20s–30s`). Mỗi acc fal.ai miễn phí dùng cho 1 clip để tránh kẹt poll ở clip thứ 2 (và không dùng `H3 Max Turbo Reference to Video` vì bị giới hạn `5s`).

### Quy trình 5 bước trên fal.ai:
1. **Chia prompt (`Part 1` & `Part 2`):**
   - **Phần 1 (`00:00 – 00:15` — `H3 Max Text to Video`):** Bỏ CTA cuối. **BẮT BUỘC đẩy `0.5–1` giây cuối (`00:14–00:15`) thành góc máy `medium-wide` hoặc `two-shot` / `group-shot` rõ mặt đủ các nhân vật cần dùng cho Phần 2**.
   - **Phần 2 (`00:00 – 00:10` hoặc `00:00 – 00:15` — `H3 Max Image to Video`):** Mô tả cảnh mở đầu nối tiếp trực tiếp từ khung hình cuối Phần 1; giữ CTA **`FULL STORY IN THE COMMENT`** ở ~2 giây cuối.
2. **Chạy Acc 1 (`H3 Max Text to Video`):**
   - Chọn model **`H3 Max Text to Video`** trong dropdown.
   - **Lưu ý quan trọng khi dán prompt:** Trong ô `[contenteditable="true"]`, việc chọn model sẽ chèn sẵn thẻ/chip `@H3 Max Text to Video`. Tuyệt đối **KHÔNG dùng `selectAll`** để dán prompt vì sẽ xóa mất thẻ model; phải **đưa con trỏ về cuối (`range.collapse(false)`)** rồi mới `insertText`.
   - **Tự động xử lý phản hồi của fal.ai Agent:**
     - Nếu Agent hỏi xác nhận (`best-effort`, `Should I proceed?`, `would you like...`) hoặc chỉ trả lời text kế hoạch mà chưa render (`Videos: 1 left`): tự động gửi `"Yes, generate the 15s 9:16 video now."` (hoặc `"Yes, proceed."`).
     - Nếu Agent báo lỗi `HTTP 422` (`Unexpected status code: 422`): tự động bấm nút **`Retry`**.
   - Lấy URL `.mp4` qua `/api/trpc/chat.getMediaPage` khớp `chatId` và tải `part1.mp4`.
3. **Trích frame cuối làm First Frame cho Phần 2:**
   ```powershell
   ffmpeg -y -loglevel error -sseof -0.1 -i part1.mp4 -vframes 1 ref_last.png
   ```
   *(Nếu frame cuối vẫn thiếu mặt nhân vật, quét lùi khoảng `12s–14.5s` để lấy frame đủ mặt và cắt bỏ phần đuôi thừa của `part1.mp4` khi ghép.)*
4. **Chạy Acc 2 (`H3 Max Image to Video`):**
   - Upload `ref_last.png` qua `input[type="file"]`, chọn `H3 Max Image to Video`, dán Prompt Phần 2 (giữ thẻ model ở đầu ô), xử lý xác nhận/`Retry` tương tự và tải `part2.mp4`.
5. **Cắt 1 frame đầu bị trùng của Phần 2 & ghép mượt:**
   ```powershell
   ffmpeg -y -loglevel error -i part1.mp4 -c:v libx264 -crf 18 -preset veryfast -c:a aac -ar 48000 -ac 2 p1_norm.mp4
   ffmpeg -y -loglevel error -i part2.mp4 -vf "select=gte(n\,1),setpts=PTS-STARTPTS" -c:v libx264 -crf 18 -preset veryfast -c:a aac -ar 48000 -ac 2 p2_trim.mp4
   ffmpeg -y -loglevel error -f concat -safe 0 -i concat.txt -c copy final_output.mp4
   ```

---

## PHẦN 4: SKILL `cinematic-video-prompt-v3` (NGUYÊN TẮC CỐT LÕI)

1. **Source Fidelity:** Giữ nguyên 100% cốt truyện, thứ tự sự kiện, nhân vật, quan hệ nhân quả, cái kết và lời thoại nguyên văn (không tóm tắt, không bịa chi tiết không có trong video).
2. **Physical Execution:** Mô tả rõ hành động bắt đầu → diễn biến → kết thúc, ánh mắt, tay cầm đạo cụ, biểu cảm thay đổi theo từng beat thời gian (`00:00`, `00:02.5`...).
3. **Grounded Realism:** Ánh sáng tự nhiên/thực tế ngoài đời, giữ nguyên lỗ chân lông, nếp nhăn, râu, mồ hôi, vết ướt trên vải, độ nặng cơ thể; không filter làm mịn da, không bloom, không slow-motion vô cớ.
4. **Wardrobe Variation:** Đổi màu trang phục thường ngày, giữ nguyên form/chất liệu; không đổi màu đồng phục nghề nghiệp/nhận diện.
5. **Adaptive Duration & CTA:** Khớp đúng thời lượng yêu cầu (`15s / 20s / 25s / 30s`), kết thúc live với overlay `FULL STORY IN THE COMMENT`, không black screen/end card.

---

## PHẦN 5: TÀI KHOẢN, TOOL CHROME & MẸO VẬN HÀNH (`E:\tool-video-falai`)

1. **Mua mail tự động (`gmailvip.vn`):**
   - Dùng `mail_shop_cli.py` với provider `gmailvip`:
     - Product `4160` (`@oleanoml.omlo.us` / `@rosemoml.omlo.us`) hoạt động ổn định trên cả **Google**, **HappyWan** và **fal.ai**.
     - (Lưu ý: nếu đăng nhập fal.ai bằng Google bị quay về `/login?error=sign_in_blocked`, tool `wavespeed-login.exe` / `wavespeed-gui.exe` đã tích hợp sẵn logic tự chuyển sang bấm **`Sign up`** rồi bấm **`Continue with Google`** ngay lập tức.)
2. **Cấu hình Chrome chạy nền không bị khựng khi chuyển tab/cửa sổ:**
   - Luôn tách cửa sổ Chrome của tool bằng `--user-data-dir=<profile_rieng>` và `--new-window`.
   - Gắn 4 cờ chống Chrome bóp JS khi bị che khuất/thu nhỏ:
     - `--disable-background-timer-throttling`
     - `--disable-backgrounding-occluded-windows`
     - `--disable-renderer-backgrounding`
     - `--disable-features=CalculateNativeWinOcclusion`
   - Người dùng làm việc ở **cửa sổ Chrome cá nhân riêng** (không mở tab làm việc vào đúng cửa sổ Chrome mà tool đang điều khiển). Khi chạy xong video, tool vẫn tự đóng Chrome bình thường.
3. **Xóa watermark HappyWan:**
   - Script `E:\tool-video-falai\target\release\inpaint_logo.py` dùng OpenCV phát hiện và inpaint vùng logo góc dưới phải (`--pct 12`).
4. **Pool tài khoản trong ngày (`happywan_pool.py`):**
   - Chỉ dùng theo **từng ngày** (qua ngày mới tự động xóa acc cũ). Khi mở `happywan.com`, tự bấm đóng banner/dialog quảng cáo (`button[aria-label="Close dialog"]`) và `Accept All` trước khi bấm `Log in`; nếu gặp Google `"Đã đăng xuất"` / `"Signed out"`, vứt luôn acc đó và đổi acc khác.
   - Không lưu pool acc fal.ai qua ngày — ngày nào mua/dùng acc ngày hôm đó.
