// Chụp các màn chính của bản web + MockBackend để kiểm tra bằng mắt.
// Dùng: node flows.mjs [url] [tiền-tố] [phần]   (ảnh ở screenshots/<tiền-tố>-*.png)
// [phần]: "core" (đăng nhập, chat, phase 4) | "media" (phase 5: ảnh/tệp/sticker/xem ảnh) | bỏ trống = tất cả.
// Cờ dev của MockBackend nằm trong hash URL: #logged-in, #qr-wait, #qr-scanned, #qr-expired,
// #qr-declined, #qr-error, #kicked, #offline (xem crates/app/src/backend/mock.rs).
import { chromium } from "@playwright/test";
import { mkdirSync } from "node:fs";

const base = (process.argv[2] ?? "http://localhost:8081").replace(/\/$/, "");
const prefix = process.argv[3] ?? "ui";
const part = process.argv[4] ?? "all";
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

// --- Phase 5: media (ảnh, tệp, kéo-thả, dán ảnh, sticker, xem ảnh, panel thông tin)
async function mediaFlow() {
  const p = await open("#logged-in");
  await wait(p, 1500);
  await p.getByText("Nhóm Dự án Rust").first().click();
  await wait(p, 800);

  // Ảnh PNG thật vẽ bằng canvas (để khay xem trước / bong bóng hiện ảnh thật).
  const png = async (hue, label, w = 640, h = 420) =>
    Buffer.from(
      await p.evaluate(
        ([hue, label, w, h]) => {
          const c = document.createElement("canvas");
          c.width = w;
          c.height = h;
          const g = c.getContext("2d");
          const grad = g.createLinearGradient(0, 0, w, h);
          grad.addColorStop(0, `hsl(${hue},80%,70%)`);
          grad.addColorStop(1, `hsl(${(hue + 60) % 360},70%,45%)`);
          g.fillStyle = grad;
          g.fillRect(0, 0, w, h);
          g.fillStyle = "rgba(255,255,255,.85)";
          g.beginPath();
          g.arc(w * 0.72, h * 0.3, h * 0.13, 0, Math.PI * 2);
          g.fill();
          g.fillStyle = "rgba(0,0,0,.35)";
          g.beginPath();
          g.moveTo(0, h);
          g.lineTo(w * 0.3, h * 0.55);
          g.lineTo(w * 0.55, h * 0.8);
          g.lineTo(w * 0.8, h * 0.5);
          g.lineTo(w, h * 0.75);
          g.lineTo(w, h);
          g.fill();
          g.fillStyle = "#fff";
          g.font = `bold ${Math.round(h / 9)}px sans-serif`;
          g.fillText(label, 24, h / 6);
          return c.toDataURL("image/png").split(",")[1];
        },
        [hue, label, w, h],
      ),
      "base64",
    );

  // Chọn ảnh + tệp → khay xem trước.
  await p.locator("#pick-image").setInputFiles([
    { name: "bien-nha-trang.png", mimeType: "image/png", buffer: await png(190, "Nha Trang") },
    { name: "doi-che.png", mimeType: "image/png", buffer: await png(100, "Đồi chè", 420, 560) },
    { name: "pho-co.png", mimeType: "image/png", buffer: await png(40, "Phố cổ", 600, 400) },
    { name: "hoang-hon.png", mimeType: "image/png", buffer: await png(260, "Hoàng hôn", 600, 400) },
  ]);
  await p.locator("#pick-file").setInputFiles([
    { name: "KeHoach_Sprint13.pdf", mimeType: "application/pdf", buffer: Buffer.alloc(734_003, 7) },
    { name: "du-lieu-thu.xlsx", mimeType: "", buffer: Buffer.alloc(52_000, 3) },
  ]);
  await wait(p, 500);
  const box = p.locator("textarea");
  await box.fill("Ảnh chuyến đi với kế hoạch sprint sau nhé");
  await wait(p, 200);
  await shot(p, "attach-tray");

  // Gửi: tệp trước (đang gửi…), chữ sau.
  await box.press("Enter");
  await wait(p, 350);
  await shot(p, "sending-image");
  await wait(p, 4500);
  await shot(p, "sent-image");

  // Tệp gửi lỗi (tên có "loi") → "Gửi không thành công", không có nút gửi lại.
  await p.locator("#pick-file").setInputFiles([
    { name: "bao-cao-loi.zip", mimeType: "application/zip", buffer: Buffer.alloc(2_400_000, 1) },
  ]);
  await wait(p, 300);
  await box.press("Enter");
  await wait(p, 2000);
  await shot(p, "file-failed");

  // Kéo-thả tệp vào khung chat → overlay, thả → khay.
  const dropPng = (await png(300, "Kéo thả", 500, 360)).toString("base64");
  await p.evaluate((b64) => {
    const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
    const dt = new DataTransfer();
    dt.items.add(new File([bytes], "keo-tha.png", { type: "image/png" }));
    dt.items.add(new File(["xin chào"], "ghi-chu.txt", { type: "text/plain" }));
    window.__dt = dt;
    const main = document.querySelector("main");
    main.dispatchEvent(new DragEvent("dragenter", { bubbles: true, cancelable: true, dataTransfer: dt }));
    main.dispatchEvent(new DragEvent("dragover", { bubbles: true, cancelable: true, dataTransfer: dt }));
  }, dropPng);
  await wait(p, 300);
  await shot(p, "drop-overlay");
  await p.evaluate(() => {
    const main = document.querySelector("main");
    main.dispatchEvent(new DragEvent("drop", { bubbles: true, cancelable: true, dataTransfer: window.__dt }));
  });
  await wait(p, 600);

  // Dán ảnh từ clipboard vào ô soạn tin.
  const pastePng = (await png(20, "Ảnh dán", 480, 320)).toString("base64");
  await p.evaluate((b64) => {
    const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
    const dt = new DataTransfer();
    dt.items.add(new File([bytes], "image.png", { type: "image/png" }));
    const ta = document.getElementById("composer-input");
    ta.focus();
    ta.dispatchEvent(new ClipboardEvent("paste", { bubbles: true, cancelable: true, clipboardData: dt }));
  }, pastePng);
  await wait(p, 700);
  await shot(p, "drop-paste-tray");
  console.log(`Khay sau khi thả + dán: ${await p.locator("[data-testid='attach-tray'] [title]").count()} mục có tiêu đề`);
  await box.press("Enter");
  await wait(p, 4000);

  // Bảng sticker: gợi ý → tìm "haha" → gửi.
  await p.locator("[title='Gửi sticker']").click();
  await wait(p, 700);
  await shot(p, "sticker-picker");
  await p.getByPlaceholder("Tìm sticker").fill("haha");
  await wait(p, 900);
  await shot(p, "sticker-search");
  await p.locator("[role='dialog'] [title='Gửi sticker']").first().click();
  await wait(p, 900);
  await shot(p, "sticker-sent");

  // Trình xem ảnh: mở ảnh mới gửi, lùi về ảnh trước, Esc đóng.
  await p.locator("#msg-scroll [title='Xem ảnh']").last().click();
  await wait(p, 500);
  await shot(p, "lightbox");
  await p.keyboard.press("ArrowLeft");
  await p.keyboard.press("ArrowLeft");
  await wait(p, 400);
  await shot(p, "lightbox-prev");
  await p.keyboard.press("Escape");
  await wait(p, 300);
  console.log(`Trình xem ảnh còn mở sau Esc: ${await p.locator("[aria-label='Xem ảnh']").count()}`);

  // Panel thông tin: lưới ảnh/video, file, link + "Xem tất cả".
  await p.locator("aside").last().evaluate((el) => (el.scrollTop = 260));
  await wait(p, 300);
  await shot(p, "info-panel");
  await p.locator("aside").last().getByText("Xem tất cả").first().click();
  await wait(p, 400);
  await shot(p, "info-expanded");
  await p.locator("aside").last().locator("[title='Xem ảnh']").first().click();
  await wait(p, 500);
  await shot(p, "info-lightbox");
  await p.keyboard.press("Escape");

  // Mở tệp: bản web mở tab mới / tải về.
  const [download] = await Promise.all([
    p.waitForEvent("download", { timeout: 3000 }).catch(() => null),
    p.locator("#msg-scroll a[download='KeHoach_Sprint13.pdf']").first().click(),
  ]);
  console.log(`Bấm tệp PDF → tải về: ${download ? download.suggestedFilename() : "không"}`);
}

if (part === "all" || part === "core") {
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

  // --- Phase 4 phần 2: @nhắc tên, chuyển tiếp, tắt thông báo, gửi lại, "đã xem", badge.
  p = await open("#logged-in");
  await wait(p, 1500);
  console.log(`Tiêu đề trang (badge): ${await p.title()}`);
  await p.getByText("Nhóm Dự án Rust").first().click();
  await wait(p, 800);
  const box = p.locator("textarea");
  await box.click();
  await box.pressSequentially("Chào @");
  await wait(p, 400);
  await shot(p, "mention-popup");
  await box.pressSequentially("mi");
  await wait(p, 400);
  await shot(p, "mention-filter");
  await box.press("Enter"); // chọn người đầu tiên
  await box.pressSequentially("và @tất");
  await wait(p, 400);
  await box.press("Tab");
  await box.pressSequentially("xem bản build mới nhé");
  await wait(p, 300);
  await shot(p, "mention-picked");
  await box.press("Enter");
  await wait(p, 4000); // gửi + trả lời tự động (→ mark_seen sau ~1 giây)
  await shot(p, "mention-sent");
  console.log(`mark_seen theo hội thoại: ${JSON.stringify(await p.evaluate(() => window.__nhanSeen ?? {}))}`);

  // Menu tin nhắn → Chuyển tiếp.
  const textMsg = p.locator("#msg-scroll .group\\/msg").filter({ hasText: "xem bản build mới nhé" }).last();
  await textMsg.hover();
  await textMsg.locator("[title='Thêm']").click();
  await wait(p, 300);
  await shot(p, "message-menu");
  await p.getByText("Chuyển tiếp", { exact: true }).first().click();
  await wait(p, 400);
  const dlg = p.getByRole("dialog");
  await dlg.getByText("Gia đình 🏠").click();
  await dlg.getByText("Lớp K62 CNTT").click();
  await wait(p, 200);
  await shot(p, "forward-dialog");
  await dlg.getByPlaceholder("Tìm hội thoại").fill("cau long");
  await wait(p, 300);
  await shot(p, "forward-search");
  await dlg.locator("button", { hasText: "Chuyển tiếp" }).last().click();
  await wait(p, 900);
  await shot(p, "forward-done");

  // Tắt thông báo qua menu ngữ cảnh.
  await p.getByText("Minh Anh", { exact: true }).first().click({ button: "right" });
  await wait(p, 300);
  await shot(p, "conv-menu-mute");
  await p.getByText("Tắt thông báo", { exact: true }).first().click();
  await wait(p, 600);
  console.log(`Tiêu đề trang sau khi tắt thông báo Minh Anh: ${await p.title()}`);
  await p.getByText("Minh Anh", { exact: true }).first().click();
  await wait(p, 600);
  await shot(p, "muted");

  // Gửi lại tin lỗi.
  await p.getByText("Trần Bảo", { exact: true }).first().click();
  await wait(p, 600);
  await shot(p, "failed-resend-btn");
  await p.locator("#msg-scroll [title='Gửi lại tin nhắn này']").click();
  await wait(p, 200);
  await shot(p, "resending");
  await wait(p, 1200);
  await shot(p, "resent");

  // --- Mất kết nối hẳn → nút "Kết nối lại".
  p = await open("#logged-in&offline-hard");
  await wait(p, 3200);
  await shot(p, "offline-hard");
  await p.getByText("Kết nối lại", { exact: true }).click();
  await wait(p, 300);
  await shot(p, "reconnecting");
  await wait(p, 1200);
  await shot(p, "reconnected");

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
}

if (part === "all" || part === "media") {
  await mediaFlow();
}

console.log(errors.length ? `Lỗi console:\n${errors.join("\n")}` : "Không có lỗi console");
await browser.close();
