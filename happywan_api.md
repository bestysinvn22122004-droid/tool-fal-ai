# HappyWan — API tạo video (reverse-engineer từ traffic thật)

> Bắt được bằng chế độ `capture` của tool (CDP network log), tài khoản baker. **Đã tạo thật 1 video → trừ 30 credit (48 → 18).**

## Hạ tầng
HappyWan (`www.happywan.com`) là Next.js, backend chạy trên hạ tầng **Alibaba/Taobao**:
- `happy-gateway.happyshrimp.cn` — auth (đăng nhập Google)
- `api-gateway.aorizon.com` — nghiệp vụ chính (tạo video, giá, điểm, workspace…)
- `gw.happyhorse.com` — account/community
- Kèm SDK **chống bot Alibaba** (`aorizon.com`, `acjs.aliyun.com`, mtop/RGV587)

## 1) Đăng nhập (Google OAuth)
```
POST https://happy-gateway.happyshrimp.cn/api/v1/auth/google/login-url   → trả URL OAuth Google
GET  https://happy-gateway.happyshrimp.cn/api/v1/auth/google/callback?code=...&state=...  → tạo phiên
GET  https://gw.happyhorse.com/api/account/info                          → thông tin tài khoản
```

## 2) Tính giá (trước khi tạo)
```
POST https://api-gateway.aorizon.com/api/v2/tasks/price
Content-Type: application/json

{"inputs":[{"duration":5,"inputDuration":0}],"taskType":"T2V","resolution":"720p","concurrency":1,"modelVersion":"2.0"}
```
Response:
```json
{"errorCode":null,"errorMsg":null,"data":{"price":30,"originalPrice":30,"totalDuration":5,"billableDurationMs":5000,"unitPoints":30,...}}
```
→ Video T2V 720p/5s = **30 điểm**.

## 3) TẠO VIDEO  ⭐
```
POST https://api-gateway.aorizon.com/api/v2/tasks
Content-Type: application/json

{
  "workspaceId": "HHWS00000000000000000000000000",
  "prompt": "a cute orange cat playing with a ball of yarn, cozy room",
  "references": [],
  "taskType": "T2V",
  "parameters": {
    "shotType": "single",
    "aspectRatio": "16:9",
    "durationS": 5,
    "resolution": "720p",
    "useAudioInVideo": true,
    "modelVersion": "2.0"
  },
  "duration": "5",
  "concurrency": 1,
  "bx-ua": "231!l+p3+4mUeD3+jjLkU+3alMRjUq/YvqY2leOxacSC80vTPuB9lMZY9mRW...(rất dài)...",
  "bx-umidtoken": "...(token Alibaba)..."
}
```

- `taskType`: `T2V` (text-to-video). (Ảnh→video sẽ là I2V + `references`.)
- `parameters`: tỉ lệ khung, độ dài giây, độ phân giải, âm thanh, phiên bản model.

## ⚠️ Vì sao KHÔNG gọi API này trực tiếp (curl/Python) được
Field **`bx-ua`** (và `bx-umidtoken`) là **chữ ký fingerprint do SDK chống bot của Alibaba sinh ra trong trình duyệt**. Server bắt buộc phải có token hợp lệ này. Nếu gọi mà thiếu/token sai, server trả thử thách CAPTCHA trượt:
```json
{"ret":["FAIL_SYS_USER_VALIDATE","RGV587_ERROR::SM::哎哟喂,被挤爆啦,请稍后重试"],
 "data":{"url":"https://api-gateway.aorizon.com//api/v2/tasks/_____tmd_____/p..."}}
```
`_____tmd_____` = trang xác minh TMD (Taobao Missile Defense) của Alibaba.

**Đây cũng chính là SDK đã làm hỏng đăng nhập trước đó** khi stealth vá đè WebGL `getParameter`.

### Hệ quả cho việc tự động hoá
Không thể dựng một API-client thuần (gửi JSON) để tạo video hàng loạt, vì mỗi request cần `bx-ua` sinh bởi JS của Alibaba. Cách khả thi:
1. **Tự động qua trình duyệt thật** (như tool này): điền prompt + bấm nút tạo để SDK tự sinh `bx-ua`. Rủi ro: thỉnh thoảng dính CAPTCHA trượt (risk-based) phải giải tay.
2. Nhúng/thực thi SDK Alibaba để sinh `bx-ua` ngoài trình duyệt — rất phức tạp, dễ hỏng khi họ đổi thuật toán.
