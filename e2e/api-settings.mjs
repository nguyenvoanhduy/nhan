// Kiểm tra mục "API cho bot" trong Cài đặt (bản web, MockBackend).
// Dùng: node api-settings.mjs [url]
import { chromium } from "@playwright/test";
import { mkdirSync } from "node:fs";

const url = process.argv[2] ?? "http://localhost:8081";
mkdirSync("screenshots", { recursive: true });
const browser = await chromium.launch();
const p = await browser.newPage({ viewport: { width: 1440, height: 900 } });
const errors = [];
p.on("pageerror", (e) => errors.push(e.message));
p.on("console", (m) => m.type() === "error" && errors.push(m.text()));
await p.goto(url, { waitUntil: "networkidle" });
await p.waitForTimeout(1200);

await p.locator("nav [title='Cài đặt']").click();
await p.getByRole("button", { name: "API cho bot" }).click();
const box = p.locator("[data-testid=api-settings]");
await box.scrollIntoViewIfNeeded();
await p.waitForTimeout(400);
await box.screenshot({ path: "screenshots/api-off.png" });

await box.getByRole("switch").click();
await p.waitForTimeout(700);
await box.getByRole("button", { name: "Hiện" }).click();
await p.waitForTimeout(200);
const token = await box.locator("[data-testid=api-token]").innerText();
const status = await box.getByRole("status").innerText();
await box.screenshot({ path: "screenshots/api-on.png" });

await box.getByRole("button", { name: "Tạo mới" }).click();
await p.waitForTimeout(600);
const token2 = await box.locator("[data-testid=api-token]").innerText();

await box.getByLabel("Cổng của API").fill("80");
await p.waitForTimeout(200);
const portErr = await box.getByText("Cổng phải là số").count();
await box.getByLabel("Cổng của API").fill("1");
await box.getByLabel("Cổng của API").fill("18000");
await box.getByRole("button", { name: "Áp dụng" }).click();
await p.waitForTimeout(700);
const status2 = await box.getByRole("status").innerText();

await p.locator("html").evaluate((h) => h.classList.add("dark"));
await p.waitForTimeout(200);
await box.screenshot({ path: "screenshots/api-on-dark.png" });

console.log(JSON.stringify({ status, token, token2, portErr, status2 }, null, 1));
console.log(errors.length ? `Lỗi console:\n${errors.join("\n")}` : "Không có lỗi console");
await browser.close();
