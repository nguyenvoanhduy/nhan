// Chụp các màn chính của bản web + MockBackend để kiểm tra bằng mắt.
// Dùng: node flows.mjs [url] [tiền-tố] [phần]   (ảnh ở screenshots/<tiền-tố>-*.png)
// [phần]: "core" (đăng nhập, chat, phase 4) | "media" (phase 5: ảnh/tệp/sticker/xem ảnh)
//         | "phase6" (danh bạ, nhóm, tìm trong hội thoại, cài đặt, giao diện tối)
//         | "phase65" (bình chọn, danh thiếp, vị trí, nhắc hẹn, trang cá nhân, quản trị nhóm theo vai
//           trò, bảng tin, thẻ phân loại, lưu về máy, giao diện tối)
//         | "phase66" (album + chú thích, video, ghi âm/tin thoại, thêm phương án bình chọn, thanh
//           ghim, hộp thoại từ panel thông tin, giao diện tối) | bỏ trống = tất cả.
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
  await wait(p, 200);
  await p.getByRole("menuitem", { name: "Cho đến khi được mở lại" }).click();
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

// --- Phase 6: danh bạ, thêm bạn, tạo/quản lý nhóm, tìm trong hội thoại, cài đặt, giao diện tối
async function phase6Flow() {
  const p = await open("#logged-in");
  await wait(p, 1500);

  // Danh bạ: bạn bè A–Z, nhóm, lời mời.
  await p.locator("nav [title='Danh bạ']").click();
  await wait(p, 400);
  await shot(p, "contacts-friends");
  await p.getByPlaceholder("Tìm bạn").fill("minh");
  await wait(p, 200);
  await shot(p, "contacts-friends-filter");
  await p.getByText("Danh sách nhóm", { exact: true }).click();
  await wait(p, 300);
  await shot(p, "contacts-groups");
  await p.getByText("Lời mời kết bạn", { exact: true }).click();
  await wait(p, 300);
  await shot(p, "contacts-requests");
  // Bỏ qua một lời mời, đồng ý một lời mời.
  await p.getByRole("button", { name: "Từ chối" }).last().click();
  await p.getByRole("button", { name: "Đồng ý" }).first().click();
  await wait(p, 700);
  await shot(p, "contacts-requests-after");

  // Thêm bạn: không tìm thấy / người lạ / đã là bạn.
  await p.locator("main ~ * [title='Thêm bạn'], aside [title='Thêm bạn']").first().click();
  await wait(p, 200);
  const phone = p.locator("#add-friend-phone");
  await phone.fill("0912345678");
  await phone.press("Enter");
  await wait(p, 800);
  await shot(p, "add-friend-notfound");
  await phone.fill("0900000001");
  await phone.press("Enter");
  await wait(p, 800);
  await shot(p, "add-friend-found");
  await p.getByRole("button", { name: "Kết bạn", exact: true }).click();
  await wait(p, 200);
  await shot(p, "add-friend-compose");
  await p.getByRole("button", { name: "Gửi lời mời" }).click();
  await wait(p, 700);
  await shot(p, "add-friend-sent");
  await phone.fill("0900000002");
  await phone.press("Enter");
  await wait(p, 800);
  await shot(p, "add-friend-already");
  await p.getByRole("dialog").getByRole("button", { name: "Huỷ" }).click();

  // Tạo nhóm từ nút ở danh sách hội thoại.
  await p.locator("nav [title='Tin nhắn']").click();
  await wait(p, 300);
  await p.locator("aside [title='Tạo nhóm']").click();
  await wait(p, 200);
  await p.getByPlaceholder("Nhập tên nhóm (không bắt buộc)").fill("Đi Đà Lạt 🌲");
  await p.getByRole("dialog").getByText("Bố", { exact: true }).click();
  await wait(p, 150);
  await shot(p, "create-group-one");
  await p.getByRole("dialog").getByText("Chị Hương", { exact: true }).click();
  await p.getByRole("dialog").getByText("Lê Thu Hà", { exact: true }).click();
  await wait(p, 150);
  await shot(p, "create-group");
  await p.getByRole("dialog").getByRole("button", { name: "Tạo nhóm" }).click();
  await wait(p, 1200);
  await shot(p, "create-group-done");

  // Quản lý nhóm ở panel thông tin: đổi tên, thêm, xoá thành viên, rời nhóm.
  await p.locator("[title='Đổi tên nhóm']").click();
  const nameInput = p.getByLabel("Tên nhóm");
  await nameInput.fill("Đà Lạt tháng 12");
  await wait(p, 100);
  await shot(p, "group-rename");
  await nameInput.press("Enter");
  await wait(p, 700);
  await p.getByText("Thêm thành viên", { exact: true }).click();
  await wait(p, 200);
  await p.getByRole("dialog").getByText("Ngô Quỳnh", { exact: true }).click();
  await shot(p, "group-add-members");
  await p.getByRole("dialog").getByRole("button", { name: "Thêm", exact: true }).click();
  await wait(p, 900);
  const member = p.locator("aside .group\\/member", { hasText: "Lê Thu Hà" });
  await member.hover();
  await member.locator("[title='Thao tác với thành viên']").click();
  await p.getByRole("menuitem", { name: "Xoá khỏi nhóm" }).click();
  await wait(p, 200);
  await shot(p, "group-remove-confirm");
  await p.getByRole("dialog").getByRole("button", { name: "Xoá khỏi nhóm" }).click();
  await wait(p, 900);
  await shot(p, "group-info");
  await p.getByText("Rời nhóm", { exact: true }).click();
  await wait(p, 200);
  await shot(p, "group-leave-confirm");
  await p.getByRole("dialog").getByRole("button", { name: "Rời nhóm" }).click();
  await wait(p, 900);
  await shot(p, "group-left");

  // Tìm trong hội thoại → chọn kết quả cũ (phải tải thêm trang) → cuộn tới + nháy sáng.
  await p.getByText("Nhóm Dự án Rust").first().click();
  await wait(p, 600);
  await p.locator("[title='Tìm trong hội thoại']").click();
  await p.locator("#thread-search-input").fill("plan");
  await wait(p, 300);
  await shot(p, "search-in-chat");
  await p.locator("#thread-search-input").fill("clippy");
  await wait(p, 200);
  await p.locator("[data-hit]").last().click();
  await wait(p, 500);
  await shot(p, "search-jump");

  // Cài đặt: sáng → tối; phím gửi Ctrl+Enter.
  await p.locator("nav [title='Cài đặt']").click();
  await wait(p, 400);
  await shot(p, "settings-light");
  await p.getByRole("radio", { name: /Tối/ }).click();
  await wait(p, 300);
  await shot(p, "settings-dark");
  await p.getByText("Nhấn Ctrl+Enter để gửi", { exact: true }).click();
  await p.getByText("Dữ liệu", { exact: true }).first().click();
  await wait(p, 500);
  await p.getByRole("button", { name: "Xoá bộ nhớ đệm" }).click();
  await wait(p, 1000);
  await shot(p, "settings-dark-data");

  // Giao diện tối ở các màn khác.
  await p.locator("nav [title='Tin nhắn']").click();
  await wait(p, 300);
  await p.getByText("Nhóm Dự án Rust").first().click();
  await wait(p, 600);
  await shot(p, "dark-chat");
  await p.locator("textarea").fill("Dòng 1");
  await p.locator("textarea").press("Enter");
  await p.locator("textarea").type("Dòng 2 (Ctrl+Enter để gửi)");
  await wait(p, 200);
  await shot(p, "dark-composer-ctrl-enter");
  await p.locator("textarea").press("Control+Enter");
  await wait(p, 600);
  await p.locator("nav [title='Danh bạ']").click();
  await wait(p, 300);
  await shot(p, "dark-contacts");
  await p.locator("aside [title='Thêm bạn']").click();
  await p.locator("#add-friend-phone").fill("0900000001");
  await p.locator("#add-friend-phone").press("Enter");
  await wait(p, 800);
  await shot(p, "dark-add-friend");

  // Cài đặt được nhớ sau khi tải lại trang.
  await p.reload({ waitUntil: "networkidle" });
  await wait(p, 1500);
  await shot(p, "dark-reload");
}


// --- Phase 6.5: bình chọn, thẻ đặc biệt, trang cá nhân, quản trị nhóm, bảng tin, phân loại, lưu tệp
async function phase65Flow() {
  const p = await open("#logged-in");
  await wait(p, 1500);
  const info = p.locator("aside").filter({ hasText: /Thông tin (nhóm|hội thoại)/ });
  const dialog = p.getByRole("dialog");
  const convItem = (name) => p.locator("aside .group").filter({ hasText: name }).first();
  const member = (name) => info.locator(".group\\/member", { hasText: name });
  const pngBytes = async (hue) =>
    Buffer.from(
      await p.evaluate((hue) => {
        const c = document.createElement("canvas");
        c.width = c.height = 256;
        const g = c.getContext("2d");
        g.fillStyle = `hsl(${hue},70%,60%)`;
        g.fillRect(0, 0, 256, 256);
        g.fillStyle = "#fff";
        g.beginPath();
        g.arc(128, 100, 52, 0, Math.PI * 2);
        g.fill();
        g.fillRect(48, 170, 160, 90);
        return c.toDataURL("image/png").split(",")[1];
      }, hue),
      "base64",
    );

  // Thẻ phân loại: chip lọc, chấm màu, menu "Phân loại".
  await shot(p, "labels-chips");
  await p.locator("[data-label='1']").click();
  await wait(p, 300);
  await shot(p, "labels-filter");
  await p.getByRole("tab", { name: "Tất cả" }).click();
  await convItem("Phạm Quốc Huy").click({ button: "right" });
  await wait(p, 200);
  await p.getByRole("button", { name: "Phân loại" }).click();
  await wait(p, 200);
  await shot(p, "labels-menu");
  await p.getByRole("menuitemradio", { name: "Công việc" }).click();
  await wait(p, 600);
  await p.locator("[data-label='1']").click();
  await wait(p, 300);
  await shot(p, "labels-assigned");
  await p.getByRole("tab", { name: "Tất cả" }).click();

  // Nhóm mình là trưởng nhóm: bình chọn, nhắc hẹn, bảng tin, thành viên, quản lý nhóm.
  await convItem("Nhóm Dự án Rust").click();
  await wait(p, 1200);
  await shot(p, "rust-chat");
  const poll501 = p.locator("#msg-scroll [data-poll='501']");
  await poll501.scrollIntoViewIfNeeded();
  await wait(p, 200);
  await shot(p, "poll-card");
  await poll501.getByRole("button", { name: /Thứ Tư/ }).click();
  await wait(p, 700);
  await shot(p, "poll-voted");
  await poll501.getByRole("button", { name: "Xem chi tiết" }).click();
  await wait(p, 300);
  await shot(p, "poll-detail");
  await dialog.locator("[title='Đóng']").click();
  const poll502 = p.locator("#msg-scroll [data-poll='502']");
  await poll502.getByRole("button", { name: /Cơm tấm/ }).click();
  await wait(p, 700);
  await poll502.getByRole("button", { name: "Xem chi tiết" }).click();
  await wait(p, 300);
  await shot(p, "poll-anon-detail");
  await dialog.locator("[title='Đóng']").click();

  // Thành viên: menu theo vai trò (trưởng nhóm → phó nhóm / thành viên thường).
  await info.evaluate((el) => (el.scrollTop = 0));
  await shot(p, "group-owner-info");
  const deputy = member("Trần Bảo");
  await deputy.scrollIntoViewIfNeeded();
  await deputy.hover();
  await deputy.locator("[title='Thao tác với thành viên']").click();
  await wait(p, 200);
  await shot(p, "member-menu-owner-deputy");
  await p.keyboard.press("Escape");
  await p.locator(".fixed.inset-0.z-30").first().click({ position: { x: 600, y: 300 } });
  const plain = member("Minh Anh");
  await plain.hover();
  await plain.locator("[title='Thao tác với thành viên']").click();
  await wait(p, 200);
  await shot(p, "member-menu-owner-member");
  await p.getByRole("menuitem", { name: "Bổ nhiệm phó nhóm" }).click();
  await wait(p, 700);
  await shot(p, "member-made-deputy");
  const plain2 = member("Phạm Quốc Huy");
  await plain2.hover();
  await plain2.locator("[title='Thao tác với thành viên']").click();
  await p.getByRole("menuitem", { name: "Chuyển quyền trưởng nhóm" }).click();
  await wait(p, 200);
  await shot(p, "transfer-confirm");
  await dialog.getByRole("button", { name: "Huỷ" }).click();

  // Quản lý nhóm: cài đặt quyền, chờ duyệt, link mời.
  await info.getByRole("button", { name: "Quản lý nhóm" }).click();
  await wait(p, 600);
  await info.getByText("Cài đặt quyền").scrollIntoViewIfNeeded();
  await shot(p, "group-manage");
  await info.getByRole("switch", { name: "Chặn thành viên tạo bình chọn" }).click();
  await wait(p, 600);
  await info.getByText(/Chờ duyệt/).scrollIntoViewIfNeeded();
  await shot(p, "group-pending");
  await info.getByRole("button", { name: "Duyệt", exact: true }).first().click();
  await wait(p, 900);
  await info.locator("[data-invite-link]").scrollIntoViewIfNeeded();
  await shot(p, "group-pending-approved");
  await info.getByRole("button", { name: "Sao chép" }).click();
  await wait(p, 200);
  await shot(p, "invite-link-copied");

  // Bảng tin: tạo ghi chú, xem tất cả, bấm tin ghim cũ → khung chat nhảy tới tin đó.
  await info.evaluate((el) => (el.scrollTop = 0));
  await info.getByRole("button", { name: "Tạo ghi chú" }).click();
  await dialog.getByLabel("Nội dung ghi chú").fill("Demo thứ 6 tuần này: mỗi người chuẩn bị 5 phút trình bày phần mình làm.");
  await dialog.getByText("Ghim lên đầu hội thoại").click();
  await shot(p, "create-note");
  await dialog.getByRole("button", { name: "Tạo ghi chú" }).click();
  await wait(p, 900);
  const board = info.locator("[data-board]");
  await board.getByRole("button", { name: "Xem tất cả" }).click();
  await wait(p, 600);
  await shot(p, "board");
  await board.getByRole("button", { name: /PLAN\.md/ }).click();
  await wait(p, 900);
  await shot(p, "board-jump");

  // Tạo bình chọn từ ô soạn tin.
  await p.locator("footer [title='Tạo bình chọn']").click();
  await wait(p, 200);
  await dialog.getByLabel("Chủ đề bình chọn").fill("Liên hoan cuối năm tổ chức ở đâu?");
  await dialog.locator("[data-poll-option='0']").fill("Nhà hàng lẩu");
  await dialog.locator("[data-poll-option='1']").fill("Quán nướng");
  await dialog.getByRole("button", { name: "Thêm phương án" }).click();
  await dialog.locator("[data-poll-option='2']").fill("Đặt đồ ăn về văn phòng");
  await dialog.getByText("Cho chọn nhiều phương án").click();
  await dialog.getByText("Đặt thời hạn").click();
  await wait(p, 150);
  await shot(p, "create-poll");
  await dialog.getByRole("button", { name: "Tạo bình chọn" }).click();
  await wait(p, 1200);
  await shot(p, "poll-created");

  // Lưu về máy: tệp trong bong bóng → thông báo "Mở thư mục".
  const fileMsg = p.locator("#msg-scroll .group\\/file", { hasText: "BaoCao_Sprint12.pdf" });
  await fileMsg.scrollIntoViewIfNeeded();
  await fileMsg.locator("[title='Lưu về máy']").click();
  await wait(p, 800);
  await shot(p, "save-toast");
  await p.getByRole("button", { name: "Mở thư mục" }).click();
  const revealed = await p.evaluate(() => window.__nhanRevealed);
  if (!revealed || !revealed.endsWith("BaoCao_Sprint12.pdf")) errors.push(`phase65: reveal_path sai: ${revealed}`);
  // Lưu ảnh từ trình xem ảnh (tên trùng lần 2 → hậu tố).
  const img = p.locator("#msg-scroll [title='Xem ảnh']").first();
  await img.scrollIntoViewIfNeeded();
  await img.click();
  await wait(p, 300);
  await p.locator("[title='Lưu ảnh vào thư mục Tải về']").click();
  await wait(p, 800);
  await shot(p, "lightbox-save");
  await p.keyboard.press("Escape");

  // Giải tán nhóm: phải gõ đúng tên.
  await info.getByText("Giải tán nhóm", { exact: true }).scrollIntoViewIfNeeded();
  await info.getByText("Giải tán nhóm", { exact: true }).click();
  await dialog.getByLabel("Tên nhóm cần giải tán").fill("Nhóm Dự án");
  await shot(p, "disperse-confirm");
  await dialog.getByRole("button", { name: "Huỷ" }).click();

  // Nhóm mình là phó nhóm: chỉ xoá được thành viên thường.
  await convItem("Lớp K62 CNTT").click();
  await wait(p, 900);
  await shot(p, "group-deputy-info");
  const k62 = member("Đỗ Ngọc Lan");
  await k62.scrollIntoViewIfNeeded();
  await k62.hover();
  await k62.locator("[title='Thao tác với thành viên']").click();
  await wait(p, 200);
  await shot(p, "member-menu-deputy");
  await p.locator(".fixed.inset-0.z-30").first().click({ position: { x: 600, y: 300 } });
  const owner = member("Đinh Công Minh");
  await owner.hover();
  if (await owner.locator("[title='Thao tác với thành viên']").count()) errors.push("phase65: phó nhóm thấy menu với trưởng nhóm");

  // Nhóm mình là thành viên thường (khoá đổi tên, ghi chú, bình chọn): không có thao tác quản trị.
  await convItem("CLB Cầu lông Q.7").click();
  await wait(p, 900);
  await shot(p, "group-member-info");
  if (await info.locator("[title='Đổi tên nhóm']").count()) errors.push("phase65: thành viên thường thấy nút đổi tên");
  if (await info.getByRole("button", { name: "Quản lý nhóm" }).count()) errors.push("phase65: thành viên thường thấy Quản lý nhóm");
  if (await p.locator("footer [title='Tạo bình chọn']").count()) errors.push("phase65: thành viên thường thấy Tạo bình chọn");
  const m = member("Hồ Mỹ Linh");
  await m.hover();
  if (await m.locator("[title='Thao tác với thành viên']").count()) errors.push("phase65: thành viên thường thấy menu thành viên");

  // Nhắc hẹn (Gia đình).
  await convItem("Gia đình").click();
  await wait(p, 900);
  await p.locator("[data-reminder]").first().scrollIntoViewIfNeeded();
  await shot(p, "reminder");

  // Danh thiếp + vị trí (Minh Anh) → trang cá nhân người lạ / bạn bè, tên gợi nhớ.
  await convItem("Minh Anh").click();
  await wait(p, 900);
  await p.locator("[data-contact]").scrollIntoViewIfNeeded();
  await shot(p, "contact-location");
  await p.locator("[data-contact]").getByRole("button", { name: "Xem hồ sơ" }).click();
  await wait(p, 700);
  await shot(p, "profile-stranger");
  await dialog.getByRole("button", { name: "Kết bạn" }).click();
  await wait(p, 200);
  await dialog.getByRole("button", { name: "Gửi lời mời" }).click();
  await wait(p, 1000);
  await shot(p, "profile-request-sent");
  await dialog.locator("[title='Đóng']").click();
  await p.locator("main header [title='Xem trang cá nhân']").click();
  await wait(p, 700);
  await shot(p, "profile-friend");
  await dialog.locator("[title='Đặt tên gợi nhớ']").click();
  await dialog.getByLabel("Tên gợi nhớ").fill("Minh Anh (cà phê)");
  await shot(p, "profile-alias-edit");
  await dialog.getByLabel("Tên gợi nhớ").press("Enter");
  await wait(p, 1000);
  await shot(p, "profile-alias-saved");
  await dialog.getByRole("button", { name: "Huỷ kết bạn" }).click();
  await wait(p, 200);
  await shot(p, "profile-unfriend-confirm");
  await dialog.last().getByRole("button", { name: "Huỷ", exact: true }).click();
  await dialog.locator("[title='Đóng']").first().click();
  // Người đã bị chặn.
  await convItem("Hồ Mỹ Linh").click();
  await wait(p, 600);
  await p.locator("main header [title='Xem trang cá nhân']").click();
  await wait(p, 700);
  await shot(p, "profile-blocked");
  await dialog.locator("[title='Đóng']").click();

  // Hồ sơ của tôi: xem, sửa, đổi ảnh đại diện.
  await p.locator("nav > button").first().click();
  await p.getByRole("button", { name: "Hồ sơ của tôi" }).click();
  await wait(p, 700);
  await shot(p, "my-profile");
  await p.locator("#my-avatar-input").setInputFiles([
    { name: "anh-dai-dien.png", mimeType: "image/png", buffer: await pngBytes(205) },
  ]);
  await wait(p, 1200);
  await shot(p, "my-profile-avatar");
  await dialog.getByRole("button", { name: "Cập nhật" }).click();
  await wait(p, 200);
  await shot(p, "my-profile-edit");
  await dialog.getByRole("button", { name: "Huỷ" }).click();
  await dialog.locator("[title='Đóng']").click();

  // Giao diện tối.
  await p.locator("nav [title='Cài đặt']").click();
  await wait(p, 300);
  await p.getByRole("radio", { name: /Tối/ }).click();
  await p.locator("nav [title='Tin nhắn']").click();
  await wait(p, 300);
  await convItem("Nhóm Dự án Rust").click();
  await wait(p, 900);
  await p.locator("#msg-scroll [data-poll='501']").scrollIntoViewIfNeeded();
  await shot(p, "dark-polls");
  await info.getByRole("button", { name: "Quản lý nhóm" }).click();
  await wait(p, 600);
  await info.getByText("Cài đặt quyền").scrollIntoViewIfNeeded();
  await shot(p, "dark-group-manage");
  await member("Trần Bảo").scrollIntoViewIfNeeded();
  await member("Trần Bảo").hover();
  await member("Trần Bảo").locator("[title='Thao tác với thành viên']").click();
  await shot(p, "dark-member-menu");
  await p.locator(".fixed.inset-0.z-30").first().click({ position: { x: 600, y: 300 } });
  await p.locator("#msg-scroll [data-poll='503']").scrollIntoViewIfNeeded();
  await p.locator("#msg-scroll [data-poll='503']").getByRole("button", { name: "Xem chi tiết" }).click();
  await wait(p, 300);
  await shot(p, "dark-poll-closed-detail");
  await dialog.locator("[title='Đóng']").click();
  await p.locator("footer [title='Tạo bình chọn']").click();
  await dialog.getByLabel("Chủ đề bình chọn").fill("Ai đi team building?");
  await shot(p, "dark-create-poll");
  await dialog.getByRole("button", { name: "Huỷ" }).click();
  await convItem("Minh Anh").click();
  await wait(p, 900);
  await p.locator("[data-contact]").scrollIntoViewIfNeeded();
  await shot(p, "dark-cards");
  await p.locator("[data-contact]").getByRole("button", { name: "Xem hồ sơ" }).click();
  await wait(p, 700);
  await shot(p, "dark-profile");
  await dialog.locator("[title='Đóng']").click();
  await convItem("Gia đình").click({ button: "right" });
  await p.getByRole("button", { name: "Phân loại" }).click();
  await wait(p, 200);
  await shot(p, "dark-labels-menu");
  await p.keyboard.press("Escape");
  await p.locator(".fixed.inset-0.z-40").first().click({ position: { x: 600, y: 300 } });
  await convItem("Gia đình").click();
  await wait(p, 900);
  await p.locator("[data-reminder]").first().scrollIntoViewIfNeeded();
  await shot(p, "dark-reminder");
  const famFile = p.locator("#msg-scroll [title='Xem ảnh']").first();
  await famFile.click();
  await p.locator("[title='Lưu ảnh vào thư mục Tải về']").click();
  await wait(p, 800);
  await shot(p, "dark-lightbox-save");
  await p.keyboard.press("Escape");
  await p.locator("nav > button").first().click();
  await p.getByRole("button", { name: "Hồ sơ của tôi" }).click();
  await wait(p, 700);
  await dialog.getByRole("button", { name: "Cập nhật" }).click();
  await shot(p, "dark-my-profile-edit");
}

// --- Phase 6.6: album + chú thích, video, tin nhắn thoại, thêm phương án, thanh ghim
async function phase66Flow() {
  // Micro giả của Chromium (tiếng bíp), tự cho phép quyền micro.
  const b = await chromium.launch({
    args: ["--use-fake-ui-for-media-stream", "--use-fake-device-for-media-stream"],
  });
  const open66 = async (hash, init) => {
    const ctx = await b.newContext({ viewport: { width: 1440, height: 860 } });
    const page = await ctx.newPage();
    if (init) await page.addInitScript(init);
    page.on("pageerror", (e) => errors.push(`66 ${hash}: ${e.message}`));
    page.on("console", (m) => m.type() === "error" && errors.push(`66 ${hash}: ${m.text()}`));
    await page.goto(`${base}/${hash}`, { waitUntil: "networkidle" });
    return page;
  };
  const p = await open66("#logged-in");
  await wait(p, 1500);
  const convItem = (name) => p.locator("aside .group").filter({ hasText: name }).first();
  const box = p.locator("#composer-input");
  const scroll = p.locator("#msg-scroll");

  // MediaRecorder trong Chromium của Playwright.
  const support = await p.evaluate(() =>
    Object.fromEntries(
      [
        "audio/mp4;codecs=mp4a.40.2",
        "audio/mp4",
        "audio/webm;codecs=opus",
        "audio/webm",
        "video/webm;codecs=vp8",
      ].map((t) => [t, window.MediaRecorder ? MediaRecorder.isTypeSupported(t) : "no MediaRecorder"]),
    ),
  );
  console.log("MediaRecorder.isTypeSupported:", JSON.stringify(support));

  // Ảnh PNG thật vẽ bằng canvas.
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
          g.fillStyle = "#fff";
          g.font = `bold ${Math.round(h / 8)}px sans-serif`;
          g.fillText(label, 24, h / 5);
          return c.toDataURL("image/png").split(",")[1];
        },
        [hue, label, w, h],
      ),
      "base64",
    );

  // Album nhận được: 6 ảnh (+2), video, tin thoại.
  await convItem("Lê Thu Hà").click();
  await wait(p, 1200);
  await shot(p, "album-6");
  await p.locator("[data-album='6'] [title='Xem thêm 2 ảnh']").click();
  await wait(p, 400);
  await shot(p, "album-lightbox");
  await p.keyboard.press("Escape");
  const thVideo = p.locator("[data-video-msg]").first();
  await thVideo.locator("button[title='Phát video']").click();
  await wait(p, 1500);
  await shot(p, "video-unplayable");

  await convItem("Gia đình").click();
  await wait(p, 1000);
  await p.locator("[data-album='3']").scrollIntoViewIfNeeded();
  await shot(p, "album-3-caption");

  // Nhóm: thanh ghim, album 2 ảnh, tin thoại phát được, thêm phương án.
  await convItem("Nhóm Dự án Rust").click();
  await wait(p, 1200);
  await shot(p, "pinned-bar");
  await p.locator("[data-testid='pinned-bar'] button[aria-expanded]").click();
  await wait(p, 300);
  await shot(p, "pinned-list");
  await p.locator("[data-testid='pinned-bar'] [role='listitem']").last().click();
  await wait(p, 900);
  await shot(p, "pinned-jump");
  await p.locator("[data-testid='pinned-bar'] [title='Mở bảng tin nhóm']").click();
  await wait(p, 800);
  await shot(p, "pinned-open-board");
  await p.locator("main header [title='Thông tin hội thoại']").click();
  await scroll.evaluate((el) => (el.scrollTop = 0));
  await wait(p, 300);

  await p.locator("[data-album='2']").scrollIntoViewIfNeeded();
  await shot(p, "album-2-caption");
  const voice = p.locator("[data-voice-msg]").first();
  await voice.scrollIntoViewIfNeeded();
  await voice.locator("button[title='Nghe tin nhắn thoại']").click();
  await wait(p, 1300);
  await shot(p, "voice-playing");
  await wait(p, 2600);

  const poll = p.locator("#msg-scroll [data-poll='501']");
  await poll.scrollIntoViewIfNeeded();
  await poll.getByRole("button", { name: "Thêm phương án" }).click();
  await wait(p, 200);
  await poll.locator("[data-new-option]").fill("thứ hai, 20:00");
  await wait(p, 100);
  await shot(p, "poll-add-dup");
  await poll.locator("[data-new-option]").fill("Thứ Bảy, 9:00 sáng");
  await shot(p, "poll-add-input");
  await poll.locator("[data-new-option]").press("Enter");
  await wait(p, 800);
  await poll.scrollIntoViewIfNeeded();
  await shot(p, "poll-added");

  // Gửi album 4 ảnh + chú thích có @nhắc tên.
  await p.locator("#pick-image").setInputFiles([
    { name: "ha-long-1.png", mimeType: "image/png", buffer: await png(190, "Hạ Long 1") },
    { name: "ha-long-2.png", mimeType: "image/png", buffer: await png(130, "Hạ Long 2", 420, 560) },
    { name: "ha-long-3.png", mimeType: "image/png", buffer: await png(40, "Hạ Long 3") },
    { name: "ha-long-4.png", mimeType: "image/png", buffer: await png(260, "Hạ Long 4") },
  ]);
  await wait(p, 400);
  await box.click();
  await box.pressSequentially("@Min");
  await wait(p, 300);
  await box.press("Enter");
  await box.pressSequentially("xem album chuyến đi nhé");
  await wait(p, 200);
  await shot(p, "tray-caption");
  await box.press("Enter");
  await wait(p, 300);
  await shot(p, "album-sending");
  await wait(p, 4500);
  await shot(p, "album-4-sent");

  // Video: tạo WebM thật bằng canvas + MediaRecorder rồi chọn như tệp.
  const webm = Buffer.from(
    await p.evaluate(async () => {
      const c = document.createElement("canvas");
      c.width = 640;
      c.height = 360;
      const g = c.getContext("2d");
      const rec = new MediaRecorder(c.captureStream(30), { mimeType: "video/webm;codecs=vp8" });
      const chunks = [];
      rec.ondataavailable = (e) => e.data.size && chunks.push(e.data);
      let f = 0;
      const draw = () => {
        g.fillStyle = `hsl(${(f * 6) % 360},70%,50%)`;
        g.fillRect(0, 0, 640, 360);
        g.fillStyle = "#fff";
        g.font = "bold 56px sans-serif";
        g.fillText(`Nhắn demo ${(f / 30).toFixed(1)}s`, 40, 200);
        f++;
      };
      draw();
      rec.start(100);
      const iv = setInterval(draw, 33);
      await new Promise((r) => setTimeout(r, 2200));
      clearInterval(iv);
      const done = new Promise((r) => (rec.onstop = r));
      rec.stop();
      await done;
      const blob = new Blob(chunks, { type: "video/webm" });
      return await new Promise((ok) => {
        const r = new FileReader();
        r.onload = () => ok(String(r.result).split(",")[1]);
        r.readAsDataURL(blob);
      });
    }),
    "base64",
  );
  await p.locator("#pick-file").setInputFiles([{ name: "clip-demo.webm", mimeType: "video/webm", buffer: webm }]);
  await wait(p, 200);
  await shot(p, "video-tray-probing");
  await p.locator("[data-video-chip='ready']").waitFor({ timeout: 15000 });
  await box.fill("Clip demo giao diện mới");
  await wait(p, 200);
  await shot(p, "video-tray");
  await box.press("Enter");
  await wait(p, 400);
  await shot(p, "video-sending");
  await wait(p, 3000);
  await shot(p, "video-sent");
  await p.locator("[data-video-msg]").last().locator("button[title='Phát video']").click();
  await wait(p, 1200);
  await shot(p, "video-playing");

  // Thả 3 ảnh vào khung tin nhắn → gửi ngay thành album (không chú thích).
  const drops = [
    (await png(320, "Thả 1", 500, 360)).toString("base64"),
    (await png(20, "Thả 2", 500, 360)).toString("base64"),
    (await png(90, "Thả 3", 360, 500)).toString("base64"),
  ];
  await p.evaluate((list) => {
    const dt = new DataTransfer();
    list.forEach((b64, i) => {
      const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
      dt.items.add(new File([bytes], `tha-${i + 1}.png`, { type: "image/png" }));
    });
    const main = document.querySelector("main");
    main.dispatchEvent(new DragEvent("dragover", { bubbles: true, cancelable: true, dataTransfer: dt }));
    main.dispatchEvent(new DragEvent("drop", { bubbles: true, cancelable: true, dataTransfer: dt }));
  }, drops);
  await wait(p, 4000);
  await shot(p, "drop-album");

  // Ghi âm (micro giả) → gửi.
  await p.locator("[data-testid='mic-button']").click();
  await wait(p, 2600);
  await shot(p, "recording");
  await p.locator("[data-testid='voice-recorder'] button[title='Dừng và gửi']").click();
  await wait(p, 400);
  await shot(p, "voice-sending");
  await wait(p, 1800);
  await shot(p, "voice-sent");
  const sentVoice = p.locator("[data-voice-msg]").last();
  await sentVoice.locator("button[title='Nghe tin nhắn thoại']").click();
  await wait(p, 900);
  await shot(p, "voice-sent-playing");
  const recMime = await sentVoice.locator("audio").evaluate((a) => a.src.slice(0, 30));
  console.log("Tin thoại đã ghi:", recMime);

  // Huỷ ghi âm; đổi hội thoại khi đang ghi → huỷ.
  await p.locator("[data-testid='mic-button']").click();
  await wait(p, 1200);
  await p.locator("[data-testid='voice-recorder'] button[title='Huỷ ghi âm']").click();
  await wait(p, 300);
  await p.locator("[data-testid='mic-button']").click();
  await wait(p, 1000);
  await convItem("Minh Anh").click();
  await wait(p, 600);
  const live = await p.evaluate(() => String(window.__nhanRec));
  console.log("Sau khi đổi hội thoại khi đang ghi: __nhanRec =", live, "(null = đã huỷ)");
  await shot(p, "recording-cancelled-switch");

  // Hộp thoại mở từ panel thông tin phủ cả nav rail.
  await convItem("Nhóm Dự án Rust").click();
  await wait(p, 900);
  await p.locator("main header [title='Thông tin hội thoại']").click();
  await wait(p, 600);
  const leave = p.locator("aside").getByRole("button", { name: "Rời nhóm" });
  await leave.scrollIntoViewIfNeeded();
  await leave.click();
  await wait(p, 300);
  await shot(p, "panel-modal");
  await p.getByRole("dialog").getByRole("button", { name: "Huỷ" }).click();
  await p.locator("main header [title='Thông tin hội thoại']").click();

  // Giao diện tối.
  await p.locator("nav [title='Cài đặt']").click();
  await wait(p, 300);
  await p.getByRole("radio", { name: /Tối/ }).click();
  await p.locator("nav [title='Tin nhắn']").click();
  await wait(p, 300);
  await convItem("Lê Thu Hà").click();
  await wait(p, 1000);
  await shot(p, "dark-album-video-voice");
  await convItem("Nhóm Dự án Rust").click();
  await wait(p, 1000);
  await shot(p, "dark-sent-media");
  await p.locator("[data-testid='pinned-bar'] button[aria-expanded]").click();
  await wait(p, 300);
  await shot(p, "dark-pinned-list");
  await p.keyboard.press("Escape");
  await p.locator("[data-testid='pinned-bar'] button[aria-expanded]").click();
  const dpoll = p.locator("#msg-scroll [data-poll='501']");
  await dpoll.scrollIntoViewIfNeeded();
  await dpoll.getByRole("button", { name: "Thêm phương án" }).click();
  await dpoll.locator("[data-new-option]").fill("Chủ Nhật");
  await shot(p, "dark-poll-add");
  await dpoll.locator("[data-new-option]").press("Escape");
  await p.locator("#pick-image").setInputFiles([
    { name: "a.png", mimeType: "image/png", buffer: await png(200, "Một") },
    { name: "b.png", mimeType: "image/png", buffer: await png(330, "Hai") },
  ]);
  await p.locator("#pick-file").setInputFiles([{ name: "clip-2.webm", mimeType: "video/webm", buffer: webm }]);
  await p.locator("[data-video-chip='ready']").waitFor({ timeout: 15000 });
  await box.fill("Chú thích cho album");
  await shot(p, "dark-tray-caption");
  await p.getByRole("button", { name: "Bỏ tất cả" }).click();
  await box.fill("");
  await p.locator("[data-testid='mic-button']").click();
  await wait(p, 2000);
  await shot(p, "dark-recording");
  await p.locator("[data-testid='voice-recorder'] button[title='Huỷ ghi âm']").click();

  // Bị từ chối quyền micro → thông báo.
  const q = await open66("#logged-in", () => {
    navigator.mediaDevices.getUserMedia = () =>
      Promise.reject(new DOMException("Permission denied", "NotAllowedError"));
  });
  await wait(q, 1500);
  await q.locator("aside .group").filter({ hasText: "Minh Anh" }).first().click();
  await wait(q, 800);
  await q.locator("[data-testid='mic-button']").click();
  await wait(q, 600);
  await shot(q, "mic-denied");
  await b.close();
}

// --- Phase 6.7: kiểu chữ, mức độ, tự huỷ, cờ hội thoại, tin nhắn nhanh, xem trước link,
// lời mời vào nhóm, vào nhóm bằng link, nhắc hẹn, album theo layout id, video dọc.
async function phase67Flow() {
  const p = await open("#logged-in");
  await wait(p, 1500);
  const convItem = (name) => p.locator("aside .group").filter({ hasText: name }).first();
  const box = p.locator("#composer-input");
  const scroll = p.locator("#msg-scroll");
  const toBottom = async () => {
    await scroll.evaluate((el) => (el.scrollTop = el.scrollHeight));
    await wait(p, 400);
  };
  const ensureInfo = async () => {
    await wait(p, 600);
    if (!(await p.locator("[data-testid='reminders']").count())) {
      await p.locator("main header [title='Thông tin hội thoại']").click();
      await wait(p, 900);
    }
  };
  const closeMenu = async () => {
    await p.keyboard.press("Escape");
    await p.mouse.click(1300, 30);
    await wait(p, 200);
  };

  // Danh sách: chấm "chưa đọc" (Phạm Quốc Huy), tắt thông báo có hạn (Lớp K62), "Lưu trữ" ở cuối.
  await shot(p, "list");
  console.log(
    "marked-unread:",
    await p.locator("[data-marked-unread]").count(),
    "muted:",
    await p.locator("[data-muted]").count(),
    "hidden visible (Đỗ Ngọc Lan):",
    await p.locator("[data-testid='conv-list']").getByText("Đỗ Ngọc Lan").count(),
  );

  // Tin có kiểu chữ + "quan trọng" (Dự án Rust).
  await convItem("Nhóm Dự án Rust").click();
  await wait(p, 1000);
  await scroll.getByText("Checklist phát hành 0.1:").scrollIntoViewIfNeeded();
  await wait(p, 300);
  await shot(p, "styled");

  // Tin "khẩn cấp" + tin tự xoá 7 ngày ở header (Trần Bảo).
  await convItem("Trần Bảo").click();
  await wait(p, 900);
  await toBottom();
  await shot(p, "urgent-autodelete");
  console.log("auto-delete chip:", await p.locator("[data-testid='auto-delete-chip']").count());

  // Tin tự huỷ (Minh Anh): tin đã hết hạn không hiện.
  await convItem("Minh Anh").click();
  await wait(p, 900);
  await toBottom();
  await shot(p, "ttl");
  console.log("expired visible:", await p.getByText("Tin này đã tự huỷ").count());

  // Soạn có định dạng: thanh "Aa", Ctrl+B, màu.
  await p.locator("[data-testid='format-toggle']").click();
  await wait(p, 200);
  await box.click();
  await p.keyboard.type("Chào ");
  await p.keyboard.press("Control+b");
  await p.keyboard.type("cả nhà");
  await p.keyboard.press("Control+b");
  await p.keyboard.type(" — ");
  await p.locator("[data-testid='format-bar'] [title='Chữ màu Đỏ']").click();
  await p.keyboard.type("nhớ đúng giờ");
  await wait(p, 200);
  await shot(p, "format-typing");
  // Mức độ + tự huỷ.
  await p.locator("[data-testid='send-option-button']").click();
  await wait(p, 200);
  await shot(p, "send-option-menu");
  await p.getByRole("menuitemradio", { name: "Khẩn cấp" }).click();
  await wait(p, 100);
  if (!(await p.locator("[data-testid='send-option-menu']").count())) {
    await p.locator("[data-testid='send-option-button']").click();
  }
  await p.getByRole("menuitemradio", { name: "1 phút" }).click();
  await wait(p, 200);
  await closeMenu();
  await shot(p, "send-options");
  await box.press("Enter");
  await wait(p, 1000);
  await toBottom();
  await shot(p, "sent-styled");

  // Tin nhắn nhanh: "/" → gợi ý → Enter chèn.
  await box.click();
  await p.keyboard.type("/c");
  await wait(p, 300);
  await shot(p, "quick-popup");
  await box.press("Enter");
  await wait(p, 200);
  await shot(p, "quick-inserted");
  await box.fill("");

  // Xem trước link khi soạn, gửi thẻ link.
  await box.click();
  await p.keyboard.type("Xem cái này nhé https://www.rust-lang.org/learn");
  await wait(p, 1400);
  await shot(p, "link-preview");
  await box.press("Enter");
  await wait(p, 1600);
  await toBottom();
  await shot(p, "link-sent");

  // Menu ngữ cảnh: các mục mới + menu con.
  await convItem("Phạm Quốc Huy").click({ button: "right" });
  await wait(p, 250);
  await shot(p, "conv-menu");
  await p.locator("[data-testid='conv-menu']").getByText("Tắt thông báo", { exact: true }).click();
  await wait(p, 200);
  await shot(p, "conv-menu-mute");
  await p.getByRole("menuitem", { name: "Trong 1 giờ" }).click();
  await wait(p, 600);
  await convItem("Lớp K62 CNTT").click({ button: "right" });
  await wait(p, 250);
  await shot(p, "conv-menu-muted");
  console.log("mute-left:", await p.locator("[data-testid='mute-left']").innerText());
  await closeMenu();
  await convItem("Minh Anh").click({ button: "right" });
  await wait(p, 250);
  await p.locator("[data-testid='conv-menu']").getByText("Tin nhắn tự xoá").click();
  await wait(p, 200);
  await shot(p, "conv-menu-autodelete");
  await p.getByRole("menuitemradio", { name: "1 ngày" }).click();
  await wait(p, 700);
  await shot(p, "autodelete-header");

  // Đánh dấu chưa đọc hội thoại đang mở → đóng hội thoại, hiện chấm.
  await convItem("Minh Anh").click({ button: "right" });
  await wait(p, 250);
  await p.locator("[data-testid='conv-menu']").getByText("Đánh dấu chưa đọc").click();
  await wait(p, 700);
  await shot(p, "marked-unread");

  // Lưu trữ.
  await p.locator("[data-testid='archived-toggle']").click();
  await wait(p, 300);
  await shot(p, "archived");
  await p.locator("[data-testid='archived-toggle']").click();

  // Xoá hội thoại: hộp xác nhận.
  await convItem("Hồ Mỹ Linh").click({ button: "right" });
  await wait(p, 250);
  await p.locator("[data-testid='conv-menu']").getByText("Xoá hội thoại").click();
  await wait(p, 250);
  await shot(p, "delete-confirm");
  await p.getByRole("dialog").getByRole("button", { name: "Huỷ" }).click();
  await wait(p, 200);

  // Link mời nhóm trong tin nhắn → hộp thoại vào nhóm.
  await convItem("Vũ Hải Đăng").click();
  await wait(p, 900);
  await toBottom();
  await p.locator("[data-group-link]").first().click();
  await wait(p, 900);
  await shot(p, "join-dialog");
  await p.getByRole("dialog").getByRole("button", { name: "Tham gia nhóm" }).click();
  await wait(p, 1200);
  await shot(p, "joined");

  // Trò chuyện ẩn: gõ mã PIN vào ô tìm kiếm.
  await p.locator("#conv-search").fill("1234");
  await wait(p, 500);
  await shot(p, "hidden-search");
  await p.getByRole("button", { name: "Hiện trong danh sách" }).click();
  await wait(p, 400);
  await shot(p, "hidden-unlocked");
  await p.locator("[data-testid='hidden-banner']").getByRole("button", { name: "Khoá lại" }).click();
  await wait(p, 300);
  // Ẩn thêm một hội thoại (đã có mã PIN).
  await convItem("Phạm Quốc Huy").click({ button: "right" });
  await wait(p, 250);
  await p.locator("[data-testid='conv-menu']").getByText("Ẩn trò chuyện").click();
  await wait(p, 700);
  await shot(p, "hidden-done");

  // Panel thông tin: nhắc hẹn + tắt thông báo có thời hạn.
  await convItem("Nhóm Dự án Rust").click();
  await wait(p, 900);
  await ensureInfo();
  await p.locator("[data-testid='reminders']").scrollIntoViewIfNeeded();
  await shot(p, "reminders");
  await p.locator("[data-testid='reminders'] [title='Tạo nhắc hẹn']").click();
  await wait(p, 200);
  await p.getByRole("dialog").getByPlaceholder("Vd: Họp nhóm tuần").fill("Chốt danh sách tính năng 0.2");
  await p.getByRole("dialog").locator("select").selectOption({ label: "Hằng tuần" });
  await wait(p, 200);
  await shot(p, "reminder-create");
  await p.getByRole("dialog").getByRole("button", { name: "Tạo nhắc hẹn" }).click();
  await wait(p, 1200);
  await p.locator("[data-testid='reminders']").scrollIntoViewIfNeeded();
  await shot(p, "reminder-created");
  await p.locator("aside").last().evaluate((el) => (el.scrollTop = 0));
  await p.locator("[data-testid='info-mute']").click();
  await wait(p, 250);
  await shot(p, "info-mute-menu");
  await p.getByRole("menuitem", { name: "Cho đến 8:00 sáng" }).click();
  await wait(p, 600);
  await shot(p, "info-muted");
  await p.locator("main header [title='Thông tin hội thoại']").click();

  // Hai album cùng phút tách theo layout id + video dọc.
  await convItem("Lê Thu Hà").click();
  await wait(p, 1000);
  await scroll.getByText("Video dọc quay đồi chè", { exact: true }).scrollIntoViewIfNeeded();
  await wait(p, 300);
  await shot(p, "albums-video");
  console.log("portrait videos:", await p.locator("[data-portrait='true']").count());

  // Danh bạ: lời mời vào nhóm, vào nhóm bằng link (cần duyệt), lời mời kết bạn.
  await p.locator("nav [title='Danh bạ']").click();
  await wait(p, 300);
  await p.getByRole("button", { name: /Lời mời vào nhóm/ }).first().click();
  await wait(p, 700);
  await shot(p, "group-invites");
  await p.locator("[data-invite]").first().getByRole("button", { name: "Tham gia" }).click();
  await wait(p, 900);
  await shot(p, "group-invites-after");
  await p.getByRole("button", { name: "Vào nhóm bằng link" }).click();
  await wait(p, 200);
  const link = p.getByRole("dialog").getByPlaceholder(/Dán link nhóm/);
  await link.fill("zalo.me/g/mockduyet");
  await link.press("Enter");
  await wait(p, 900);
  await shot(p, "join-approval");
  await p.getByRole("dialog").getByRole("button", { name: "Gửi yêu cầu tham gia" }).click();
  await wait(p, 900);
  await shot(p, "join-pending");
  await p.getByRole("dialog").getByRole("button", { name: "Đóng" }).last().click();
  // Lời mời kết bạn: gửi một lời mời → "Đã gửi" → Thu hồi.
  await p.locator("aside [title='Thêm bạn']").first().click();
  await wait(p, 200);
  const phone = p.locator("#add-friend-phone");
  await phone.fill("0900000001");
  await phone.press("Enter");
  await wait(p, 800);
  await p.getByRole("button", { name: "Kết bạn", exact: true }).click();
  await wait(p, 200);
  await p.getByRole("button", { name: "Gửi lời mời" }).click();
  await wait(p, 700);
  await p.getByRole("dialog").getByRole("button", { name: "Huỷ" }).click().catch(() => {});
  await p.keyboard.press("Escape");
  await p.getByRole("button", { name: /Lời mời kết bạn/ }).first().click();
  await wait(p, 400);
  await shot(p, "requests");
  await p.locator("[data-sent]").first().getByRole("button", { name: "Thu hồi" }).click();
  await wait(p, 700);
  await shot(p, "requests-undone");

  // Cài đặt: tin nhắn nhanh + trò chuyện ẩn.
  await p.locator("nav [title='Cài đặt']").click();
  await wait(p, 300);
  await p.getByRole("button", { name: "Tin nhắn nhanh", exact: true }).click();
  await wait(p, 600);
  await shot(p, "settings-quick");
  await p.getByRole("button", { name: "Thêm tin nhắn nhanh" }).click();
  await p.locator("[data-testid='quick-editor'] input").fill("/hen");
  await p.locator("[data-testid='quick-editor'] textarea").fill("Hẹn gặp bạn lúc 9 giờ sáng mai nhé!");
  await wait(p, 200);
  await shot(p, "settings-quick-edit");
  await p.locator("[data-testid='quick-editor']").getByRole("button", { name: "Lưu" }).click();
  await wait(p, 600);
  await p.getByRole("button", { name: "Trò chuyện ẩn", exact: true }).click();
  await wait(p, 600);
  await shot(p, "settings-hidden");
  // Xoá mã PIN → đặt mã mới.
  await p.locator("[data-testid='hidden-settings']").getByRole("button", { name: "Xoá mã PIN" }).click();
  await wait(p, 200);
  await p.getByRole("dialog").getByRole("button", { name: "Xoá mã PIN" }).click();
  await wait(p, 600);
  await p.locator("[data-testid='hidden-settings']").getByRole("button", { name: "Đặt mã PIN" }).click();
  await wait(p, 200);
  await p.locator("[data-pin='Mã PIN mới']").fill("2468");
  await p.locator("[data-pin='Nhập lại mã PIN mới']").fill("2468");
  await shot(p, "pin-dialog");
  await p.locator("[data-pin='Nhập lại mã PIN mới']").press("Enter");
  await wait(p, 700);
  await shot(p, "settings-hidden-after");

  // Giao diện tối.
  await p.getByRole("button", { name: "Giao diện", exact: true }).click();
  await p.getByRole("radio", { name: /Tối/ }).click();
  await wait(p, 300);
  await shot(p, "dark-settings-quick");
  await p.locator("nav [title='Tin nhắn']").click();
  await wait(p, 300);
  await convItem("Nhóm Dự án Rust").click();
  await wait(p, 900);
  await scroll.getByText("Checklist phát hành 0.1:").scrollIntoViewIfNeeded();
  await shot(p, "dark-styled");
  await convItem("Trần Bảo").click();
  await wait(p, 900);
  await toBottom();
  await p.locator("[data-testid='format-toggle']").click();
  await box.click();
  await p.keyboard.type("/");
  await wait(p, 300);
  await shot(p, "dark-composer");
  await box.fill("https://dioxuslabs.com/learn");
  await wait(p, 1400);
  await shot(p, "dark-link-preview");
  await box.fill("");
  await convItem("Lớp K62 CNTT").click({ button: "right" });
  await wait(p, 250);
  await p.locator("[data-testid='conv-menu']").getByText("Tin nhắn tự xoá").click();
  await wait(p, 200);
  await shot(p, "dark-conv-menu");
  await closeMenu();
  await p.locator("[data-testid='archived-toggle']").click();
  await wait(p, 300);
  await shot(p, "dark-archived");
  await convItem("Nhóm Dự án Rust").click();
  await wait(p, 900);
  await ensureInfo();
  await p.locator("[data-testid='reminders']").scrollIntoViewIfNeeded();
  await shot(p, "dark-reminders");
  await p.locator("nav [title='Danh bạ']").click();
  await wait(p, 300);
  await p.getByRole("button", { name: /Lời mời vào nhóm/ }).first().click();
  await wait(p, 700);
  await p.getByRole("button", { name: "Vào nhóm bằng link" }).click();
  const link2 = p.getByRole("dialog").getByPlaceholder(/Dán link nhóm/);
  await link2.fill("https://zalo.me/g/mockrust01");
  await link2.press("Enter");
  await wait(p, 900);
  await shot(p, "dark-join-member");
  await p.getByRole("dialog").getByRole("button", { name: "Đóng" }).last().click();
  await shot(p, "dark-group-invites");
  await p.context().close();
}

if (part === "all" || part === "media") {
  await mediaFlow();
}

if (part === "all" || part === "phase6") {
  await phase6Flow();
}

if (part === "all" || part === "phase65") {
  await phase65Flow();
}

if (part === "all" || part === "phase66") {
  await phase66Flow();
}

if (part === "all" || part === "phase67") {
  await phase67Flow();
}

console.log(errors.length ? `Lỗi console:\n${errors.join("\n")}` : "Không có lỗi console");
await browser.close();
