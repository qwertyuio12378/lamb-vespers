# -*- coding: utf-8 -*-
"""生成旧版（API < 26）启动图标 PNG：圆角方形 + 圆形，写入 res/mipmap-*/。
用法：python3 tools/gen_icons.py   （需要 playwright + chromium）
"""
import os
from playwright.sync_api import sync_playwright

HERE = os.path.dirname(os.path.abspath(__file__))
RES = os.path.join(HERE, "..", "app", "src", "main", "res")
SIZES = {"mdpi": 48, "hdpi": 72, "xhdpi": 96, "xxhdpi": 144, "xxxhdpi": 192}

HORNS = ("M43.5,40 C33,33 20.5,39 19.5,51 C18.6,64 30.5,71.5 39.5,65.5",
         "M64.5,40 C75,33 87.5,39 88.5,51 C89.4,64 77.5,71.5 68.5,65.5")
TIPS = ("M35.6,68.4 C37.2,67.4 38.5,66.4 39.5,65.5",
        "M72.4,68.4 C70.8,67.4 69.5,66.4 68.5,65.5")
SKULL = ("M54,33 C60.6,33 65,38.6 65,46.4 C65,52 62.6,55.6 60.8,60.5 L58.6,72.6 "
         "C58.2,76.6 56.2,79 54,79 C51.8,79 49.8,76.6 49.4,72.6 L47.2,60.5 "
         "C45.4,55.6 43,52 43,46.4 C43,38.6 47.4,33 54,33 Z")

def emblem(scale=1.0):
    t = f'translate(54 54) scale({scale}) translate(-54 -54)'
    parts = [f'<g transform="{t}">']
    for d in HORNS:
        parts.append(f'<path d="{d}" fill="none" stroke="#1B1210" stroke-width="9.6" stroke-linecap="round" stroke-linejoin="round"/>')
    for d in HORNS:
        parts.append(f'<path d="{d}" fill="none" stroke="#E4D9BF" stroke-width="5.8" stroke-linecap="round" stroke-linejoin="round"/>')
    parts.append(f'<path d="{SKULL}" fill="#ECE3CD" stroke="#1B1210" stroke-width="1.6" stroke-linejoin="round"/>')
    parts.append('<path d="M53.2,33.6 L51.8,37.4 L54.3,40.4 L52.7,43.8" fill="none" stroke="#B5A687" stroke-width="1" stroke-linecap="round" stroke-linejoin="round"/>')
    for cx, rot in ((49.2, -16), (58.8, 16)):
        parts.append(f'<ellipse cx="{cx}" cy="51.6" rx="4" ry="5.1" fill="#150C0C" transform="rotate({rot} {cx} 51.6)"/>')
        parts.append(f'<circle cx="{cx}" cy="51.6" r="2.9" fill="#FF2D33" opacity="0.33"/>')
        parts.append(f'<circle cx="{cx}" cy="52.1" r="1.3" fill="#FF3B3F"/>')
    parts.append('<path d="M54,60.8 L57.6,68.6 L54,66.3 L50.4,68.6 Z" fill="#1B1210"/>')
    parts.append('<path d="M51.4,73.6 L51.4,76.4 M54,73.4 L54,76.8 M56.6,73.6 L56.6,76.4" fill="none" stroke="#1B1210" stroke-width="1" stroke-linecap="round"/>')
    parts.append('</g>')
    return "".join(parts)

def svg(round_icon=False):
    clip = '<clipPath id="cp"><circle cx="54" cy="54" r="54"/></clipPath>' if round_icon else \
           '<clipPath id="cp"><rect x="0" y="0" width="108" height="108" rx="23" ry="23"/></clipPath>'
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 108 108" width="108" height="108">
<defs>
<radialGradient id="g" cx="50%" cy="52%" r="62%">
  <stop offset="0%" stop-color="#55131a"/><stop offset="48%" stop-color="#230c0d"/><stop offset="100%" stop-color="#0a0606"/>
</radialGradient>
{clip}
</defs>
<g clip-path="url(#cp)">
  <rect x="0" y="0" width="108" height="108" fill="url(#g)"/>
  <circle cx="54" cy="54" r="44" fill="none" stroke="#EBE2CB" stroke-opacity="0.13" stroke-width="0.7"/>
  <circle cx="54" cy="54" r="41" fill="none" stroke="#C91520" stroke-opacity="0.35" stroke-width="1.1" stroke-dasharray="1.2 3.4"/>
  {emblem(1.0)}
</g>
</svg>'''

def main():
    with sync_playwright() as pw:
        b = pw.chromium.launch(executable_path="/usr/local/bin/chromium", headless=True, args=["--no-sandbox"])
        for variant, rnd, name in (("square", False, "ic_launcher.png"), ("round", True, "ic_launcher_round.png")):
            body = svg(rnd)
            for dpi, px in SIZES.items():
                out_dir = os.path.join(RES, "mipmap-" + dpi)
                os.makedirs(out_dir, exist_ok=True)
                pg = b.new_page(viewport={"width": px, "height": px}, device_scale_factor=1)
                pg.set_content(f'<html><body style="margin:0;background:transparent">{body.replace("width=\"108\" height=\"108\"", f"width=\"{px}\" height=\"{px}\"")}</body></html>')
                pg.wait_for_timeout(60)
                pg.screenshot(path=os.path.join(out_dir, name), omit_background=True)
                pg.close()
                print("wrote", os.path.join("mipmap-" + dpi, name), px)
        # 顺带存一份 512 的展示图，供仓库 README 使用（不参与打包）
        asset_dir = os.path.join(HERE, "..", "design")
        os.makedirs(asset_dir, exist_ok=True)
        pg = b.new_page(viewport={"width": 512, "height": 512}, device_scale_factor=1)
        pg.set_content(f'<html><body style="margin:0;background:transparent">{svg(False).replace("width=\"108\" height=\"108\"", "width=\"512\" height=\"512\"")}</body></html>')
        pg.wait_for_timeout(80)
        pg.screenshot(path=os.path.join(asset_dir, "icon-512.png"), omit_background=True)
        pg.close()
        b.close()
    print("done")

if __name__ == "__main__":
    main()