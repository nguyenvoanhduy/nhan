// Chụp ảnh giao diện để agent tự kiểm tra bằng mắt.
// Dùng: node screenshot.mjs [url] [tên-file]
import { chromium } from "@playwright/test";
import { mkdirSync } from "node:fs";

const url = process.argv[2] ?? "http://localhost:8081";
const name = process.argv[3] ?? "home";
mkdirSync("screenshots", { recursive: true });

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1440, height: 860 } });
const errors = [];
page.on("pageerror", (e) => errors.push(e.message));
page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
await page.goto(url, { waitUntil: "networkidle" });
await page.waitForTimeout(1500);
await page.screenshot({ path: `screenshots/${name}.png` });

// Thử tương tác: chọn hội thoại thứ 2, gõ và gửi một tin.
await page.getByText("Nhóm Dự án Rust").first().click();
await page.locator("textarea").fill("Tin nhắn thử từ Playwright");
await page.locator("textarea").press("Enter");
await page.waitForTimeout(500);
await page.screenshot({ path: `screenshots/${name}-sent.png` });

console.log(errors.length ? `Lỗi console:\n${errors.join("\n")}` : "Không có lỗi console");
await browser.close();
