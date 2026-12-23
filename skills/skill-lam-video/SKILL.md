---
name: skill-lam-video
description: Quy trình chuẩn làm video Facebook Reel → Migoo AI (tải reel, đọc trực tiếp video viết prompt Realistic Live-Action 10.000-20.000 ký tự, chọn model Seedance 2.5 / 2.5 Flash / HappyWan Prime / Wan 3.0 theo thời lượng, xoay tua acc log sẵn & tự mua gmailvip, xóa acc đã dùng/lỗi, xuất 2 video/link và cập nhật Excel).
---

# SKILL LÀM VIDEO

Quy trình chuẩn khép kín để chuyển đổi link Facebook Reel thành video AI hoàn chỉnh qua công cụ Migoo (`E:\migoo Dũng`) và cập nhật bảng theo dõi Excel.

---

## 1. QUY TẮC THỜI LƯỢNG & CHỌN MODEL

1. **Làm tròn thời lượng video gốc lên các mốc `15s / 20s / 25s / 30s`**:
   - Công thức làm tròn: `math.ceil(max(0.1, raw_dur - 0.15) / 5.0) * 5`, tối thiểu `15s` (trừ khi yêu cầu riêng).
   - Ví dụ: `15.07s` → `15s`; `17.05s` / `18s` → `20s`; `23s` → `25s`; `26s–30s` → `30s`.
   - Nếu video gốc dài hơn `30s` → rút gọn nhịp về mốc **`30s`** trước.
2. **Quy tắc mặc định (khi người dùng không chỉ định model riêng)**:
   - **Mặc định dùng `HappyWan Prime` cho toàn bộ các mốc thời lượng (`15s / 20s / 25s / 30s`)** *(điền `input.model = "HappyWan Prime"`, tool cũng nhận alias `happywanprime`)*.
   - **Fallback khi `HappyWan Prime` ở `30s` báo không đủ điểm (hoặc không tạo được)**: **làm lại prompt rút gọn xuống `25s`** và thử lại với `HappyWan Prime` (`25s`, `480p`) (hoặc `Seedance 2.5 Flash` `25s` nếu được yêu cầu), sau đó tiếp tục quy trình xoay tua/retry acc như cũ.
3. **Khi người dùng chỉ định model riêng (ví dụ: `"dùng HappyWan Prime"` / `"dùng happywanprime"` hoặc `"dùng Wan 3.0"`)**:
   - Dùng đúng model người dùng chỉ định cho toàn bộ lô, vẫn giữ trần **`30s`** cho `HappyWan Prime` / `Wan 3.0` (nếu `30s` báo thiếu điểm thì rút xuống `25s` gửi lại) và trần **`25s`** cho `Seedance`.
4. **Cấu hình render mặc định**:
   - Chất lượng: **`480p`** cho toàn bộ các model và toàn bộ thời lượng (`15s / 20s / 25s / 30s`).
   - Chế độ gửi: **`api-only`** qua Local GUI API (`app.py`).

---

## 2. QUY TẮC ĐỌC VIDEO & VIẾT PROMPT

1. **Tải và đọc trực tiếp**:
   - Tải Facebook Reel về `C:\Users\admin\Downloads` bằng `download_fb_reel`.
   - **KHÔNG** gọi Gemini API ngoài; dùng `read_file` xem trực tiếp file `.mp4`.
2. **Chuẩn Realistic Live-Action (Thật chân thật)**:
   - Phong cách đời thực chân thật, không bóng bẩy kiểu phim Hollywood, không color-grading giả, không hiệu ứng bloom hay slow-motion thừa.
   - Da người có lỗ chân lông, nếp nhăn tự nhiên; vải vóc có nếp gấp và trọng lượng thật; ánh sáng tự nhiên/thực tế ngoài đời; âm thanh foley và môi trường thật.
3. **BẮT BUỘC lấy đầy đủ 100% mọi chi tiết trong video & độ dài `12,000 – 20,000` ký tự**:
   - **Zero Omission (Không được bỏ sót bất kỳ chi tiết nào có thật trong video):** Khi xem `.mp4` từ `00:00` đến hết, bắt buộc mô tả đầy đủ 100%:
     1. **Mọi nhân vật (chính + phụ + quần chúng/nền):** tuổi, giới tính, kiểu tóc, râu/ria, màu da, kính, trang sức/nhẫn/đồng hồ, vị trí đứng/ngồi (trái/giữa/phải, tiền cảnh/hậu cảnh).
     2. **Mọi shot/cú cắt & chuyển động vật lý:** đủ từng góc máy (`00:00` → hết), hướng nhìn, động tác tay/chân/cầm nắm/di chuyển từ lúc bắt đầu → diễn biến → kết thúc.
     3. **Mọi dấu vết biểu cảm & cơ thể:** giọt nước mắt, đỏ mũi/mắt, giọt mồ hôi, vết bầm/máu/sẹo, vết nước/cafe ướt trên áo, cái nhíu mày, nhếch mép, run môi, thở hắt, đổi sắc mặt.
     4. **Mọi đạo cụ, chữ viết/nhãn dán nhìn thấy được & bối cảnh nền:** mọi vật cầm tay/trên bàn/trên tường, chữ viết/con số/tem nhãn trên giấy tờ/màn hình/huy hiệu/biển số, nội thất, đèn, cửa kính, rèm, thời tiết (mưa/tuyết), xe cộ, thú cưng, ánh sáng và phản chiếu trên kính/sàn/gỗ.
     5. **Mọi câu thoại & âm thanh thực tế:** chép đủ nguyên văn từng câu thoại khớp người nói + mọi tiếng thở hắt, cười nhạo, khóc, tiếng thú kêu, tiếng chuông/điện thoại, đóng cửa, xê dịch ghế, tiếng bước chân.
   - **Kiểm tra độ dài `12000 <= len(prompt) <= 20000`:** Độ dài phải đạt bằng cách **viết đủ, sâu và chi tiết mọi thứ có thật trong video**, **CẤM** viết sáo rỗng, lặp câu khẩu hiệu hay bịa thêm tình tiết không có trong video gốc để câu ký tự.
   - Đủ các phần (`A. CORE PRODUCTION & REALISM DIRECTIVE`, `B. CHARACTER LOCK & WARDROBE CONTINUITY`, `C. ENVIRONMENT & SPATIAL LAYOUT`, `D. MICRO-BEAT TIMELINE & CAMERA BLOCKING`, `E. EXACT DIALOGUE & AUDIO SPECIFICATION`, `F. FACIAL CONTINUITY, LIGHTING & NEGATIVE CONSTRAINTS`, `G. CAMERA, LENS & PHYSICAL REALISM DISCIPLINE`).
4. **Giữ nguyên cốt truyện & lời thoại gốc**:
   - Giữ đúng cốt truyện, thứ tự sự kiện, nhân vật, bối cảnh và từng câu thoại gốc khớp video (chỉ đổi từ chửi thề nặng nếu cần né bộ lọc kiểm duyệt Migoo).
5. **Đổi màu quần áo thường ngày**:
   - Tự động đổi **chỉ màu sắc** trang phục thường ngày của nhân vật (giữ nguyên kiểu dáng, form, chất liệu).
   - **KHÔNG đổi màu** các trang phục/đồng phục đặc thù mang tính nhận diện (tù nhân, biker, cảnh sát, quân đội, thẩm phán, y tế, váy cưới cô dâu, đồng phục hầu gái...).
6. **CTA cuối video (`FULL STORY IN THE COMMENT`)**:
   - Trong ~2 giây cuối cùng, hiển thị chữ in hoa trắng đậm có bóng mờ ở vùng an toàn dưới-giữa: `FULL STORY IN THE COMMENT`.
   - **Đè trực tiếp lên cảnh live đang chạy tiếp** — **CẤM** màn hình đen, fade-to-black, đứng hình (freeze-frame) hoặc end card rời.
7. **Lưu file prompt**:
   - Lưu tại `E:\migoo Dũng\reel_prompts\fb_reel_<key>_<dur>s.txt`.

---

## 3. QUY TẮC TÀI KHOẢN, CHẠY VIDEO & DỌN DẸP

1. **Số lượng & nơi lưu**:
   - Mỗi link reel tạo **2 video** (`<key>.mp4`, `<key>_2.mp4`) lưu tại `E:\Hoàng công việc\ctv 27-11`.
   - Có thể chạy **song song nhiều key tách luồng độc lập** (kể cả khác số giây `15s/20s/25s/30s` và khác model) bằng [run_parallel_keys.py](file:///E:/migoo%20D%C5%A9ng/run_parallel_keys.py) (`--workers 2..3`, mặc định `--stagger-sec 180` giãn cách 3 phút giữa mỗi key để tránh lỗi dịch vụ bận), hoặc chạy tuần tự qua `app.py`.
2. **Ưu tiên acc log sẵn trước khi mua mới**:
   - Kiểm tra pool (`acc_pool.json` / `accounts.txt` / `output\`) dùng hết các acc đã log sẵn trước; hết pool mới tự động mua thêm acc qua API (`gmailvip` theo `config.json`).
3. **Xử lý khi thiếu điểm / lỗi**:
   - Nếu acc báo **hết / không đủ điểm**, **dừng acc đó ngay** (không cố gửi lại prompt nhiều lần) để chuyển sang acc log sẵn khác hoặc tự mua acc mới.
   - Mỗi key retry tối đa **2 acc**; nếu vẫn `0` video hợp lệ thì **skip** và ghi `LỖI (SKIP)` (hoặc `thiếu 1 video` nếu được `1/2`).
   - Video tải về bị ngắn hơn ngưỡng hợp lệ hoặc hỏng sẽ bị tự động xóa.
4. **Xóa folder acc sau khi chạy**:
   - Acc nào chạy xong (tải video về được) hoặc bị lỗi đều tự động **xóa thư mục `E:\migoo Dũng\output\<email>`**.

---

## 4. CẬP NHẬT EXCEL & BÁO CÁO

- Sau mỗi key (hoặc sau từng luồng trong chế độ song song), cập nhật vào [danh_sach_reel_migoo.xlsx](file:///C:/Users/admin/Downloads/danh_sach_reel_migoo.xlsx) **luôn sắp xếp đúng thứ tự tăng dần theo số key** (`key194`, `key195`, `key196`...) và đánh lại `STT` tuần tự dù các luồng xong trước/sau khác nhau.
- Báo ngắn gọn trạng thái từng key cho người dùng kèm link clickable tới file video, prompt và Excel.
