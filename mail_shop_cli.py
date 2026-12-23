# -*- coding: utf-8 -*-
"""CLI bridge cho GUI Rust gọi API mua mail (gmailvip.vn / 1trieumail.com)."""

import argparse
import json
import sys

from gmailvip_api import buy_product, get_mail_provider, get_products, get_profile


def main():
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8")
    parser = argparse.ArgumentParser()
    sub = parser.add_subparsers(dest="cmd", required=True)

    p_check = sub.add_parser("check")
    p_check.add_argument("--provider", default="gmailvip")
    p_check.add_argument("--key", required=True)

    p_buy = sub.add_parser("buy")
    p_buy.add_argument("--provider", default="gmailvip")
    p_buy.add_argument("--key", required=True)
    p_buy.add_argument("--product", required=True)
    p_buy.add_argument("--amount", type=int, default=1)

    args = parser.parse_args()
    prov = get_mail_provider(args.provider)
    base_url = prov["base_url"]

    try:
        if args.cmd == "check":
            prof = get_profile(args.key, base_url=base_url)
            cats = get_products(args.key, base_url=base_url)
            products = []
            for c in cats:
                cname = c.get("name") or ""
                for p in c.get("products") or []:
                    products.append({
                        "id": str(p.get("id") or ""),
                        "name": str(p.get("name") or ""),
                        "category": cname,
                        "price": p.get("price", 0),
                        "amount": p.get("amount", 0),
                    })
            print(json.dumps({
                "ok": True,
                "username": prof.get("username", ""),
                "money_raw": prof.get("money_raw", "0"),
                "products": products,
            }, ensure_ascii=False))
        elif args.cmd == "buy":
            res = buy_product(args.key, args.product, args.amount, base_url=base_url)
            money_raw = ""
            try:
                prof = get_profile(args.key, base_url=base_url)
                money_raw = prof.get("money_raw", "")
            except Exception:
                pass
            print(json.dumps({
                "ok": True,
                "lines": res.get("lines") or [],
                "msg": res.get("msg") or "Mua thành công",
                "money_raw": money_raw,
            }, ensure_ascii=False))
    except Exception as exc:
        print(json.dumps({"ok": False, "error": str(exc)}, ensure_ascii=False))


if __name__ == "__main__":
    main()
