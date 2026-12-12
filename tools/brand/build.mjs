// Sinh bộ nhận diện Nhắn từ assets/brand/logo.svg:
//  - logo-wordmark.svg / logo-wordmark-white.svg (chữ đã chuyển thành path, không cần font)
//  - logo-glyph-white.svg (bong bóng trắng, dấu "ắ" khoét rỗng — dùng trên nền xanh, tray)
//  - png/icon-{16..1024}.png, icon.ico (Windows), preview.html + preview.png
// Chạy: cd tools/brand; npm install; node build.mjs
import { chromium } from "@playwright/test";
import opentype from "opentype.js";
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const brand = resolve(root, "assets/brand");
const iconSvg = readFileSync(resolve(brand, "logo.svg"), "utf8");
const iconInner = iconSvg.replace(/^[\s\S]*?<svg[^>]*>/, "").replace(/<\/svg>\s*$/, "").replace(/<title>.*?<\/title>/, "");

// ---------- Wordmark ----------
const font = opentype.loadSync(resolve(root, "assets/fonts/BeVietnamPro-Bold.ttf"));
function wordmark(textColor) {
  const fontSize = 300;
  const path = font.getPath("Nhắn", 0, 0, fontSize);
  const bb = path.getBoundingBox();
  const iconSize = 512;
  const gap = 110;
  const textH = bb.y2 - bb.y1;
  // Căn giữa chữ theo chiều dọc so với icon (dựa trên cao chữ "N", không tính dấu).
  const capH = font.charToGlyph("N").getBoundingBox().y2 * (fontSize / font.unitsPerEm);
  const baseline = iconSize / 2 + capH / 2;
  const tx = iconSize + gap - bb.x1;
  const width = Math.ceil(iconSize + gap + (bb.x2 - bb.x1) + 8);
  const top = Math.min(0, Math.floor(baseline + bb.y1));
  const height = Math.max(iconSize, Math.ceil(baseline + bb.y2)) - top;
  const d = font.getPath("Nhắn", tx, baseline, fontSize).toPathData(2);
  return {
    svg: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 ${top} ${width} ${height}" width="${Math.round(width / 4)}" height="${Math.round(height / 4)}">
  <title>Nhắn</title>
  <svg x="0" y="0" width="512" height="512" viewBox="0 0 512 512">${iconInner}</svg>
  <path d="${d}" fill="${textColor}"/>
</svg>
`,
    textH,
  };
}
writeFileSync(resolve(brand, "logo-wordmark.svg"), wordmark("#0b1f44").svg);
writeFileSync(resolve(brand, "logo-wordmark-white.svg"), wordmark("#ffffff").svg);

// ---------- Glyph trắng (dấu khoét rỗng) ----------
writeFileSync(
  resolve(brand, "logo-glyph-white.svg"),
  `<svg xmlns="http://www.w3.org/2000/svg" viewBox="88 110 336 304" width="336" height="304">
  <title>Nhắn</title>
  <mask id="m">
    <rect x="0" y="0" width="512" height="512" fill="#fff"/>
    <g fill="none" stroke="#000" stroke-linecap="round">
      <path d="M190 248 Q256 326 322 248" stroke-width="30"/>
      <path d="M244 204 L280 158" stroke-width="28"/>
    </g>
  </mask>
  <g fill="#ffffff" mask="url(#m)">
    <rect x="100" y="118" width="312" height="244" rx="122"/>
    <path d="M150 318 C150 360 136 386 112 404 C152 402 188 388 212 356 Z"/>
  </g>
</svg>
`,
);

// ---------- PNG + ICO ----------
const sizes = [16, 24, 32, 48, 64, 128, 256, 512, 1024];
mkdirSync(resolve(brand, "png"), { recursive: true });
const browser = await chromium.launch();
const page = await browser.newPage();
const pngs = {};
for (const s of sizes) {
  await page.setViewportSize({ width: s, height: s });
  await page.setContent(
    `<html><body style="margin:0;background:transparent"><img src="data:image/svg+xml;base64,${Buffer.from(iconSvg).toString("base64")}" width="${s}" height="${s}" style="display:block"></body></html>`,
  );
  pngs[s] = await page.screenshot({ omitBackground: true, clip: { x: 0, y: 0, width: s, height: s } });
  writeFileSync(resolve(brand, `png/icon-${s}.png`), pngs[s]);
}

const icoSizes = [16, 24, 32, 48, 64, 128, 256];
const header = Buffer.alloc(6 + 16 * icoSizes.length);
header.writeUInt16LE(0, 0);
header.writeUInt16LE(1, 2);
header.writeUInt16LE(icoSizes.length, 4);
let offset = header.length;
icoSizes.forEach((s, i) => {
  const e = 6 + i * 16;
  header.writeUInt8(s >= 256 ? 0 : s, e);
  header.writeUInt8(s >= 256 ? 0 : s, e + 1);
  header.writeUInt16LE(1, e + 4);
  header.writeUInt16LE(32, e + 6);
  header.writeUInt32LE(pngs[s].length, e + 8);
  header.writeUInt32LE(offset, e + 12);
  offset += pngs[s].length;
});
writeFileSync(resolve(brand, "icon.ico"), Buffer.concat([header, ...icoSizes.map((s) => pngs[s])]));

// ---------- Trang xem trước ----------
const preview = `<!doctype html><html lang="vi"><meta charset="utf-8"><title>Nhắn — bộ nhận diện</title>
<style>
  @font-face { font-family: "Be Vietnam Pro"; src: url("../fonts/BeVietnamPro-Medium.ttf"); }
  body { margin: 0; font-family: "Be Vietnam Pro", "Segoe UI", sans-serif; color: #0b1f44; background: #f5f7fa; }
  .wrap { width: 1200px; padding: 40px; box-sizing: border-box; }
  h2 { font-size: 15px; letter-spacing: .08em; text-transform: uppercase; color: #5b6b85; margin: 0 0 14px; }
  .row { display: flex; gap: 20px; margin-bottom: 28px; align-items: stretch; }
  .card { background: #fff; border-radius: 16px; padding: 28px; display: flex; align-items: center; justify-content: center; gap: 28px; flex: 1; box-shadow: 0 1px 3px rgba(11,31,68,.08); }
  .dark { background: #0f172a; }
  .blue { background: #0068ff; }
  .sizes img { display: block; }
  .rail { width: 64px; background: #0068ff; border-radius: 12px; padding: 16px 0; display: flex; flex-direction: column; align-items: center; gap: 18px; }
  .swatch { width: 120px; border-radius: 12px; overflow: hidden; background:#fff; box-shadow: 0 1px 3px rgba(11,31,68,.08); font-size: 12px; }
  .swatch div:first-child { height: 64px; }
  .swatch div:last-child { padding: 8px 10px; }
  .taskbar { background: #202020; border-radius: 12px; padding: 10px 16px; display: flex; gap: 14px; align-items: center; }
</style>
<div class="wrap">
  <h2>Logo</h2>
  <div class="row">
    <div class="card"><img src="logo-wordmark.svg" height="96"></div>
    <div class="card dark"><img src="logo-wordmark-white.svg" height="96"></div>
    <div class="card blue"><img src="logo-glyph-white.svg" height="96"></div>
  </div>
  <h2>Icon ứng dụng — các cỡ</h2>
  <div class="row">
    <div class="card sizes">${[256, 128, 64, 48, 32, 16].map((s) => `<img src="png/icon-${s === 256 ? 256 : s}.png" width="${s}" height="${s}">`).join("")}</div>
  </div>
  <h2>Ngữ cảnh sử dụng</h2>
  <div class="row">
    <div class="card" style="gap:40px">
      <div class="rail"><img src="logo-glyph-white.svg" width="34"><div style="width:28px;height:28px;border-radius:8px;background:rgba(255,255,255,.25)"></div><div style="width:28px;height:28px;border-radius:8px;background:rgba(255,255,255,.25)"></div></div>
      <div class="taskbar"><img src="png/icon-32.png" width="32"><div style="width:32px;height:32px;border-radius:6px;background:#3a3a3a"></div><div style="width:32px;height:32px;border-radius:6px;background:#3a3a3a"></div></div>
      <div style="display:flex;flex-direction:column;align-items:center;gap:8px;font-size:13px"><img src="png/icon-128.png" width="88" style="filter:drop-shadow(0 6px 12px rgba(0,80,214,.3))"><span>Nhắn</span></div>
    </div>
  </div>
  <h2>Màu</h2>
  <div class="row" style="gap:14px">
    ${[["#0068ff", "Primary"], ["#3b8cff", "Gradient đầu"], ["#0050d6", "Gradient cuối"], ["#0b1f44", "Chữ"], ["#e5efff", "Bong bóng mình"], ["#eef0f1", "Nền chat"]]
      .map(([c, n]) => `<div class="swatch"><div style="background:${c}"></div><div><b>${n}</b><br>${c}</div></div>`)
      .join("")}
  </div>
</div></html>`;
writeFileSync(resolve(brand, "preview.html"), preview);
const pv = await browser.newPage({ viewport: { width: 1200, height: 900 } });
await pv.goto(pathToFileURL(resolve(brand, "preview.html")).href);
await pv.waitForTimeout(300);
await pv.screenshot({ path: resolve(brand, "preview.png"), fullPage: true });
await browser.close();
console.log("Đã sinh bộ nhận diện vào", brand);
