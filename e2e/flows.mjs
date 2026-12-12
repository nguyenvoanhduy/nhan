// Chụp các màn chính của bản web + MockBackend để kiểm tra bằng mắt.
// Dùng: node flows.mjs [url] [tiền-tố]   (ảnh ở screenshots/<tiền-tố>-*.png)
// Cờ dev của MockBackend nằm trong hash URL: #logged-in, #qr-wait, #qr-scanned, #qr-expired,
// #qr-declined, #qr-error, #kicked, #offline (xem crates/app/src/backend/mock.rs).
import { chromium } from "@playwright/test";
import { mkdirSync } from "node:fs";

const base = (process.argv[2] ?? "http://localhost:8081").replace(/\/$/, "");
const prefix = process.argv[3] ?? "ui";
mkdirSync("screenshots", { recursive: true });

const browser = await chromium.launch();
const errors = [];

async function open(hash, viewport = { width: 1440, height: 860 }) {
  const ctx = await browser.newContext({ viewport });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => errors.push(`${hash}: ${e.message}`));
  page.on("console", (m) => m.type() === "error" && errors.push(`${hash}: ${m.text()}`));
  await page.goto(`${base}/${hash}`, { waitUntil: "networkidle" });
  return page;
}
const shot = (page, name) => page.screenshot({ path: `screenshots/${prefix}-${name}.png` });
const wait = (page, ms) => page.waitForTimeout(ms);

// --- Đăng nhập QR
let p = await open("#qr-wait");
await wait(p, 1800);
await shot(p, "login");
p = await open("#qr-scanned");
await wait(p, 5000);
await shot(p, "login-scanned");
p = await open("#qr-expired");
await wait(p, 3200);
await shot(p, "login-expired");
// Luồng đầy đủ: chờ quét → đã quét → xác nhận → vào app.
p = await open("");
await p.getByText("Tất cả", { exact: true }).waitFor({ timeout: 15000 });
await wait(p, 800);
await shot(p, "after-login");

// --- Màn chính
p = await open("#logged-in");
await wait(p, 1500);
await shot(p, "main");

await p.getByText("Nhóm Dự án Rust").first().click();
await wait(p, 800);
await shot(p, "group-chat");

// Rê chuột lên ảnh để hiện thao tác + bảng cảm xúc.
const img = p.locator("#msg-scroll img[alt='Hình ảnh']").first();
await img.hover();
await wait(p, 300);
await shot(p, "hover-actions");

// Trả lời tin + gửi → đang soạn → nhận trả lời tự động.
await p.locator("#msg-scroll [title='Trả lời']").last().click({ force: true });
await p.locator("textarea").fill("Mình tham gia nhé!");
await wait(p, 200);
await shot(p, "replying");
await p.locator("textarea").press("Enter");
await wait(p, 1700);
await shot(p, "typing");
await wait(p, 2500);
await shot(p, "replied");

// Cuộn lên đầu để tải trang cũ.
for (let i = 0; i < 4; i++) {
  await p.evaluate(() => {
    const el = document.getElementById("msg-scroll");
    el.scrollTop = -el.scrollHeight;
  });
  await wait(p, 400);
}
await shot(p, "scrolled-top");

// Tin của mình đang gửi / lỗi.
await p.getByText("Trần Bảo", { exact: true }).first().click();
await wait(p, 600);
await shot(p, "pending-failed");

// Tìm kiếm (không dấu).
await p.getByPlaceholder("Tìm kiếm").fill("hop");
await wait(p, 500);
await shot(p, "search");
await p.getByPlaceholder("Tìm kiếm").fill("");

// Menu ngữ cảnh hội thoại.
await p.getByText("Minh Anh", { exact: true }).first().click({ button: "right" });
await wait(p, 300);
await shot(p, "context-menu");
await p.keyboard.press("Escape");
await p.mouse.click(700, 400);

// Hộp thoại đăng xuất.
await p.locator("nav [title='Cài đặt']").click();
await wait(p, 300);
await shot(p, "account-menu");
await p.getByText("Đăng xuất", { exact: true }).first().click();
await wait(p, 300);
await shot(p, "logout");

// --- Cửa sổ hẹp: panel thông tin tự ẩn.
p = await open("#logged-in", { width: 1000, height: 700 });
await wait(p, 1200);
await p.getByText("Minh Anh", { exact: true }).first().click();
await wait(p, 600);
await shot(p, "narrow");
await p.locator("[title='Thông tin hội thoại']").click();
await wait(p, 300);
await shot(p, "narrow-info");

// --- Bị đá khỏi phiên (Zalo Web mở nơi khác)
p = await open("#logged-in&kicked");
await wait(p, 3200);
await shot(p, "kicked");

console.log(errors.length ? `Lỗi console:\n${errors.join("\n")}` : "Không có lỗi console");
await browser.close();
