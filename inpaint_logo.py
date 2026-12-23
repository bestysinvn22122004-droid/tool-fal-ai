"""Natural bottom-right HappyWan watermark removal using multi-frame OpenCV mask & inpainting."""

import argparse
import json
import re
import subprocess
from pathlib import Path

import cv2
import numpy as np

CREATE_NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)


def compute_corner_roi(width: int, height: int, pct: float = 12.0) -> tuple[int, int, int, int]:
    """Compute bottom-right ROI rectangle (x, y, w, h) sized for HappyWan watermark."""
    is_portrait = height >= width
    h_pct = max(6.0, min(28.0, pct * 0.85))
    w_pct_base = 44.0 if is_portrait else max(24.0, min(36.0, (height / max(1, width)) * 44.0))
    w_pct = max(22.0, min(55.0, w_pct_base + max(0.0, pct - 12.0) * 1.2))
    margin_r = max(2, min(20, int(width * 0.01)))
    margin_b = max(2, min(24, int(height * 0.01)))
    bw = max(24, min(width - margin_r - 2, int(width * (w_pct / 100.0))))
    bh = max(16, min(height - margin_b - 2, int(height * (h_pct / 100.0))))
    bx = max(1, width - bw - margin_r)
    by = max(1, height - bh - margin_b)
    return bx, by, bw, bh


def build_static_logo_mask(rois_bgr: list[np.ndarray]) -> np.ndarray:
    """Detect static bright logo strokes across sampled corner ROIs via morphological top-hat."""
    if not rois_bgr:
        return np.zeros((1, 1), dtype=np.uint8)
    rh, rw = rois_bgr[0].shape[:2]
    k_size = max(7, min(19, (rh // 6) | 1))
    kernel = cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (k_size, k_size))
    tophats = []
    for roi in rois_bgr:
        gray = cv2.cvtColor(roi, cv2.COLOR_BGR2GRAY)
        th = cv2.morphologyEx(gray, cv2.MORPH_TOPHAT, kernel)
        tophats.append(th.astype(np.float32))

    stack = np.stack(tophats, axis=0)
    agg = np.percentile(stack, 35, axis=0) if len(stack) > 1 else stack[0]
    roi_area = max(1, rh * rw)
    min_cc = max(4, int(roi_area * 0.0005))

    best_mask = None
    for thr in (20.0, 14.0, 9.0, 6.0):
        raw = (agg >= thr).astype(np.uint8) * 255
        num_labels, labels, stats, _ = cv2.connectedComponentsWithStats(raw, connectivity=8)
        cleaned = np.zeros_like(raw)
        for lbl in range(1, num_labels):
            if stats[lbl, cv2.CC_STAT_AREA] >= min_cc:
                cleaned[labels == lbl] = 255
        ratio = np.count_nonzero(cleaned) / roi_area
        if 0.003 <= ratio <= 0.36:
            best_mask = cleaned
            break
        if best_mask is None and ratio > 0:
            best_mask = cleaned

    if best_mask is None or np.count_nonzero(best_mask) == 0:
        return np.zeros((rh, rw), dtype=np.uint8)

    d_size = max(3, min(9, (rh // 14) | 1))
    d_kernel = cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (d_size, d_size))
    return cv2.dilate(best_mask, d_kernel, iterations=1)


def probe_video_fps(ffmpeg_exe: str, input_path: str, cap_fps: float) -> str:
    """Read stream fps via ffmpeg stderr, falling back cleanly to OpenCV FPS."""
    try:
        proc = subprocess.run(
            [ffmpeg_exe, "-i", input_path],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
            text=True,
            encoding="utf-8",
            errors="replace",
            creationflags=CREATE_NO_WINDOW,
            timeout=15,
        )
        m = re.search(r"Stream #[^\r\n]*Video:[^\r\n]*?(\d+(?:\.\d+)?)\s*(?:fps|tbr)\b", proc.stderr or "", re.I)
        if m and float(m.group(1)) > 0:
            return m.group(1)
    except Exception:
        pass
    fps = cap_fps if cap_fps and 1.0 <= cap_fps <= 240.0 else 24.0
    return f"{fps:.3f}".rstrip("0").rstrip(".")


def sample_corner_rois(input_path: str, bx: int, by: int, bw: int, bh: int, max_samples: int = 24):
    """Sample evenly spaced corner ROIs and return (rois, width, height, cap_fps)."""
    cap = cv2.VideoCapture(input_path)
    if not cap.isOpened():
        raise RuntimeError(f"Cannot open video: {input_path}")
    try:
        width = int(cap.get(cv2.CAP_PROP_FRAME_WIDTH) or 0)
        height = int(cap.get(cv2.CAP_PROP_FRAME_HEIGHT) or 0)
        cap_fps = float(cap.get(cv2.CAP_PROP_FPS) or 0.0)
        total = int(cap.get(cv2.CAP_PROP_FRAME_COUNT) or 0)
        if width <= 0 or height <= 0:
            raise RuntimeError("Invalid video dimensions")

        rois = []
        if total > 1:
            step_cnt = min(max_samples, total)
            indices = sorted({int(round(i * (total - 1) / max(1, step_cnt - 1))) for i in range(step_cnt)})
            for idx in indices:
                cap.set(cv2.CAP_PROP_POS_FRAMES, idx)
                ok, frame = cap.read()
                if ok and frame is not None:
                    rois.append(frame[by : by + bh, bx : bx + bw].copy())
        if not rois:
            while len(rois) < max_samples:
                ok, frame = cap.read()
                if not ok or frame is None:
                    break
                rois.append(frame[by : by + bh, bx : bx + bw].copy())
        return rois, width, height, cap_fps
    finally:
        cap.release()


def inpaint_video_logo(
    input_path: str,
    output_path: str,
    ffmpeg_exe: str = "ffmpeg",
    pct: float = 12.0,
    upscale: int = 0,
    sharpen: float = 0.45,
) -> dict:
    """Detect static HappyWan watermark mask, inpaint ROI per frame, and stream single-pass encode via ffmpeg."""
    cap0 = cv2.VideoCapture(input_path)
    if not cap0.isOpened():
        raise RuntimeError(f"Cannot open input video: {input_path}")
    width = int(cap0.get(cv2.CAP_PROP_FRAME_WIDTH) or 0)
    height = int(cap0.get(cv2.CAP_PROP_FRAME_HEIGHT) or 0)
    cap_fps = float(cap0.get(cv2.CAP_PROP_FPS) or 0.0)
    cap0.release()

    bx, by, bw, bh = compute_corner_roi(width, height, pct)
    rois, _, _, _ = sample_corner_rois(input_path, bx, by, bw, bh)
    mask_roi = build_static_logo_mask(rois)
    has_mask = bool(np.count_nonzero(mask_roi) > 0)
    inpaint_radius = max(3, min(7, bh // 14))
    fps_str = probe_video_fps(ffmpeg_exe, input_path, cap_fps)

    vf_parts = []
    out_w, out_h = width, height
    did_upscale = False
    if upscale > 0 and min(width, height) < upscale:
        scale = upscale / min(width, height)
        out_w = int((width * scale) // 2) * 2
        out_h = int((height * scale) // 2) * 2
        vf_parts.append(f"scale={out_w}:{out_h}:flags=lanczos")
        vf_parts.append("setsar=1")
        if sharpen > 0:
            vf_parts.append(f"cas=strength={sharpen}")
        did_upscale = True

    Path(output_path).parent.mkdir(parents=True, exist_ok=True)
    cmd = [
        ffmpeg_exe,
        "-y",
        "-loglevel",
        "error",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "bgr24",
        "-s",
        f"{width}x{height}",
        "-r",
        fps_str,
        "-i",
        "pipe:0",
        "-i",
        input_path,
        "-map",
        "0:v:0",
        "-map",
        "1:a?",
        *(["-vf", ",".join(vf_parts)] if vf_parts else []),
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-crf",
        "18",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "copy",
        "-movflags",
        "+faststart",
        output_path,
    ]

    proc = subprocess.Popen(
        cmd,
        stdin=subprocess.PIPE,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
        creationflags=CREATE_NO_WINDOW,
    )
    cap = cv2.VideoCapture(input_path)
    frames_written = 0
    try:
        while True:
            ok, frame = cap.read()
            if not ok or frame is None:
                break
            if has_mask:
                roi = frame[by : by + bh, bx : bx + bw]
                frame[by : by + bh, bx : bx + bw] = cv2.inpaint(roi, mask_roi, inpaint_radius, cv2.INPAINT_TELEA)
            proc.stdin.write(frame.tobytes())
            frames_written += 1
    finally:
        cap.release()
        if proc.stdin:
            try:
                proc.stdin.close()
            except Exception:
                pass

    stderr_bytes = proc.stderr.read() if proc.stderr else b""
    rc = proc.wait()
    if rc != 0 or frames_written == 0:
        err_msg = stderr_bytes.decode("utf-8", errors="replace").strip()
        raise RuntimeError(err_msg or f"ffmpeg exit code {rc} (frames={frames_written})")

    return {
        "ok": True,
        "frames": frames_written,
        "inWidth": width,
        "inHeight": height,
        "outWidth": out_w,
        "outHeight": out_h,
        "upscaled": did_upscale,
        "hasMask": has_mask,
        "maskPct": round(100.0 * np.count_nonzero(mask_roi) / max(1, bw * bh), 1),
    }


def main():
    parser = argparse.ArgumentParser(description="Natural HappyWan watermark removal via OpenCV TELEA inpainting")
    parser.add_argument("input", help="Input MP4 path")
    parser.add_argument("output", help="Output MP4 path")
    parser.add_argument("--ffmpeg", default="ffmpeg", help="Path to ffmpeg executable")
    parser.add_argument("--pct", type=float, default=12.0, help="Corner search scale percent")
    parser.add_argument("--upscale", type=int, default=0, help="Target short-side resolution (e.g. 720 or 1080)")
    parser.add_argument("--sharpen", type=float, default=0.45, help="CAS sharpen strength when upscaling")
    args = parser.parse_args()

    res = inpaint_video_logo(
        args.input,
        args.output,
        args.ffmpeg,
        pct=max(1.0, min(40.0, args.pct)),
        upscale=max(0, args.upscale),
        sharpen=max(0.0, min(1.0, args.sharpen)),
    )
    print(json.dumps(res, ensure_ascii=False))


if __name__ == "__main__":
    main()
