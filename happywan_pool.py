# -*- coding: utf-8 -*-
"""Quản lý pool tài khoản chưa login HappyWan (tự xóa sau 24h nếu chưa dùng)."""

import argparse
import datetime
import json
import os
import re
import shutil
import time

BASE_DIR = os.path.dirname(os.path.abspath(__file__))
POOL_PATH = os.path.join(BASE_DIR, "happywan_pool.json")
PROFILES_DIR = os.path.join(BASE_DIR, "target", "release", "profiles")


def slug_of(email: str) -> str:
    return re.sub(r"[^a-zA-Z0-9]", "_", email.strip())


def load_pool() -> list:
    if not os.path.exists(POOL_PATH):
        return []
    try:
        with open(POOL_PATH, "r", encoding="utf-8") as f:
            data = json.load(f)
            return data if isinstance(data, list) else []
    except Exception:
        return []


def save_pool(items: list) -> None:
    with open(POOL_PATH, "w", encoding="utf-8") as f:
        json.dump(items, f, ensure_ascii=False, indent=2)


def purge_expired(items: list, delete_profile: bool = True) -> tuple[list, list]:
    today = datetime.date.today()
    kept, removed = [], []
    for it in items:
        added = float(it.get("added_at", 0))
        is_today = added > 0 and datetime.date.fromtimestamp(added) == today
        if not is_today:
            removed.append(it)
            if delete_profile:
                prof = os.path.join(PROFILES_DIR, slug_of(it.get("email", "")))
                if os.path.isdir(prof):
                    shutil.rmtree(prof, ignore_errors=True)
        else:
            kept.append(it)
    return kept, removed


def main():
    p = argparse.ArgumentParser()
    sub = p.add_subparsers(dest="cmd", required=True)

    p_add = sub.add_parser("add")
    p_add.add_argument("email")
    p_add.add_argument("password")
    p_add.add_argument("--added-at", type=float, default=0.0)

    sub.add_parser("list")
    sub.add_parser("purge")

    p_pop = sub.add_parser("pop")
    p_pop.add_argument("--count", type=int, default=1)

    p_rm = sub.add_parser("remove")
    p_rm.add_argument("email")

    args = p.parse_args()
    items = load_pool()
    items, removed = purge_expired(items)
    if removed:
        print(f"[POOL] Đã tự xóa {len(removed)} acc khác ngày hôm nay: {[x['email'] for x in removed]}")

    if args.cmd == "add":
        em = args.email.strip()
        if not any(x.get("email") == em for x in items):
            ts = args.added_at if args.added_at > 0 else time.time()
            items.append({"email": em, "password": args.password.strip(), "added_at": ts})
        save_pool(items)
        print(f"[POOL] Đã lưu {em} (tổng {len(items)} acc chờ HappyWan).")
    elif args.cmd == "list":
        save_pool(items)
        print(f"[POOL] Còn {len(items)} acc chưa login HappyWan hôm nay:")
        for x in items:
            dt = datetime.datetime.fromtimestamp(float(x["added_at"])).strftime("%H:%M")
            print(f"  - {x['email']}|{x['password']} (lúc {dt})")
    elif args.cmd == "purge":
        save_pool(items)
        print(f"[POOL] Xong purge, còn {len(items)} acc hợp lệ.")
    elif args.cmd == "pop":
        taken = items[: args.count]
        rest = items[args.count :]
        save_pool(rest)
        print(json.dumps(taken, ensure_ascii=False))
    elif args.cmd == "remove":
        em = args.email.strip()
        items = [x for x in items if x.get("email") != em]
        save_pool(items)
        print(f"[POOL] Đã xóa {em} khỏi pool (còn {len(items)} acc).")


if __name__ == "__main__":
    main()
