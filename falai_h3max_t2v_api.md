# fal.ai — H3 Max Text to Video API

Model: **`minimax/h3-max/text-to-video`** (MiniMax H3 Max, bản fal post-train)
Nguồn: trang API chính thức `https://fal.ai/models/minimax/h3-max/text-to-video/api`

> Lưy ý: mình **không tạo được video** vì tài khoản fal đang **$0 credit** (nút hiện "Add credits to run"; model này tính phí, không nằm trong 2 video free/ngày). Dưới đây là API chính thức — chạy được ngay khi tài khoản có credit + `FAL_KEY`.

## Endpoint
```
POST https://queue.fal.run/minimax/h3-max/text-to-video
Authorization: Key <FAL_KEY>
Content-Type: application/json
```
fal dùng **Queue API**: submit → nhận `request_id` → poll status → fetch result.

## Tham số input
| Param | Kiểu | Bắt buộc | Mặc định | Ý nghĩa |
|---|---|---|---|---|
| `prompt` | string | **Có** | — | 1–50.000 ký tự. Mô tả video |
| `duration` | float | Không | 5 | 0.92–15 giây (output có thể dài hơn ~0.7s) |
| `resolution` | enum | Không | `"768P"` | `480P`, `768P`, `1080P` |
| `aspect_ratio` | enum | Không | `"16:9"` | `21:9`,`16:9`,`4:3`,`1:1`,`3:4`,`9:16` |
| `seed` | int\|null | Không | — | Seed ngẫu nhiên nếu bỏ trống |
| `enable_safety_checker` | bool | Không | true | Bật bộ lọc an toàn |
| `sync_mode` | bool | Không | false | Trả video base64 thay vì URL CDN |
| `prompt_expansion_mode` | string | Không | `"balanced"` | `disabled` / `balanced` (~1s) / `quality` (~30s) |
| `target_audio_url` | string\|null | Không | — | URL audio ≥2s (≤15MB) ghép làm soundtrack |

## Output
| Field | Kiểu | Mô tả |
|---|---|---|
| `video` | File | Video sinh ra (có `url`) |
| `expanded_prompt` | string\|null | Prompt sau khi mở rộng |
| `timings` | object\|null | Thời gian inference (giây) |

## Giá
Tính theo giây video: **$0.05/s @480p · $0.08/s @768p · $0.16/s @1080p**.
→ Video 5s @768p = **$0.40**.

## Ví dụ

### cURL (submit)
```bash
curl -X POST https://queue.fal.run/minimax/h3-max/text-to-video \
  -H "Authorization: Key $FAL_KEY" \
  -H "Content-Type: application/json" \
  -d '{
    "prompt": "A white kitten chases a butterfly across a sunlit garden.",
    "duration": 5,
    "resolution": "768P",
    "aspect_ratio": "16:9"
  }'
# -> { "request_id": "...", "status_url": "...", "response_url": "..." }
```
Poll + lấy kết quả:
```bash
curl https://queue.fal.run/minimax/h3-max/text-to-video/requests/<request_id>/status \
  -H "Authorization: Key $FAL_KEY"
curl https://queue.fal.run/minimax/h3-max/text-to-video/requests/<request_id> \
  -H "Authorization: Key $FAL_KEY"
```

### JavaScript (@fal-ai/client) — bản fal khuyên dùng
```js
import { fal } from "@fal-ai/client";
// fal.config({ credentials: process.env.FAL_KEY });

const result = await fal.subscribe("minimax/h3-max/text-to-video", {
  input: {
    prompt: "A white kitten chases a butterfly across a sunlit garden.",
    duration: 5,
    resolution: "768P",
    aspect_ratio: "16:9"
  },
  logs: true,
  onQueueUpdate: (u) => {
    if (u.status === "IN_PROGRESS") u.logs.forEach(l => console.log(l.message));
  },
});
console.log(result.data);      // { video: { url: ... }, ... }
console.log(result.requestId);
```

### Python
```python
import fal_client  # pip install fal-client ; export FAL_KEY=...
result = fal_client.subscribe(
    "minimax/h3-max/text-to-video",
    arguments={"prompt": "A white kitten chases a butterfly across a sunlit garden.",
               "duration": 5, "resolution": "768P", "aspect_ratio": "16:9"},
)
print(result["video"]["url"])
```

## Khác với HappyWan
fal **dễ tự động hơn nhiều**: chỉ cần `FAL_KEY` trong header, không có token chống bot kiểu `bx-ua`. Có thể gọi thẳng bằng curl/Python/Node để tạo video hàng loạt — miễn tài khoản có credit.
