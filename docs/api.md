# API cục bộ của Nhắn (cho bot)

Zalo chỉ cho **một kết nối Web realtime** trên mỗi tài khoản. Nếu bot tự đăng nhập (zca-js, ...)
trong lúc Nhắn đang mở cùng tài khoản, hai bên sẽ đá nhau liên tục (mã đóng 3000).

API cục bộ giải quyết chuyện này: **Nhắn giữ kết nối duy nhất**, bot chạy trên **cùng máy** thì
đọc tin mới và trả lời qua Nhắn. Bạn vẫn xem và chat bình thường trên giao diện Nhắn.

## Bật API

1. Mở Nhắn → **Cài đặt → API cho bot** → bật **API cục bộ**.
2. Bấm **Chép** để lấy token (dạng `nhan_` + 64 ký tự hex), rồi đưa token cho bot, ví dụ qua biến
   môi trường `NHAN_TOKEN`.
3. Địa chỉ mặc định là `http://127.0.0.1:17890` (đổi cổng được trong Cài đặt).

Token lưu trong kho khoá của hệ điều hành. Bấm **Tạo mới** thì token cũ hết hiệu lực ngay.

## Giới hạn

Nhắn không phải công cụ gửi tin hàng loạt. Vì vậy API:

- chỉ nghe ở `127.0.0.1`, máy khác trong mạng không vào được;
- chặn yêu cầu từ trình duyệt (có header `Origin`) và `Host` lạ;
- chỉ gửi vào **hội thoại đã có** trong Nhắn, không gửi tới người lạ theo id hay số điện thoại;
- giới hạn **30 tin/phút** cho mọi hội thoại cộng lại, và 1 tin/giây trong một hội thoại;
- không lộ **trò chuyện ẩn** (khoá bằng mã PIN), cả khi đọc lẫn trong luồng sự kiện;
- không có lệnh kết bạn, tạo nhóm, gửi hàng loạt, lấy danh sách thành viên.

## Xác thực

Mọi yêu cầu, kể cả WebSocket, cần header:

```
Authorization: Bearer <token>
```

Lỗi trả về dạng JSON:

```json
{ "error": { "code": "not_found", "message": "không có hội thoại này" } }
```

| HTTP | `code` | Khi nào |
|---|---|---|
| 401 | `unauthorized` | Thiếu hoặc sai token |
| 403 | `forbidden` | `Host` lạ hoặc yêu cầu từ trình duyệt |
| 404 | `not_found` | Không có hội thoại / tin này (hoặc đang ẩn) |
| 400 | `bad_request` | Dữ liệu gửi lên sai |
| 429 | `rate_limited` | Quá 30 tin/phút; có `retry_after` (giây) và header `Retry-After` |
| 503 | `not_logged_in` | Nhắn chưa đăng nhập |
| 502 | `zalo_error` | Zalo báo lỗi |

## HTTP

| Lệnh | Mô tả |
|---|---|
| `GET /v1/me` | `{ api_version, id, display_name, online }` |
| `GET /v1/conversations` | Danh sách hội thoại (mới nhất trước) |
| `GET /v1/conversations/{id}/messages?limit=50&before={message_id}` | Lịch sử, tối đa 200 tin mỗi lần |
| `POST /v1/conversations/{id}/messages` | Gửi tin: `{ "text": "...", "reply_to": "<message_id>" }` (`reply_to` tuỳ chọn). Trả `201` + tin vừa gửi |
| `POST /v1/conversations/{id}/typing` | Báo "đang soạn tin" |
| `POST /v1/conversations/{id}/seen` | Đánh dấu đã xem |
| `POST /v1/messages/{id}/reactions` | Thả cảm xúc: `{ "emoji": "❤️" }` |

Hội thoại 1-1 có `id` là id người kia, `kind` là `"user"`. Nhóm có `kind` là `"group"`.

Một tin nhắn trông như sau:

```json
{
  "id": "7712345678901",
  "thread_id": "123456789",
  "thread_kind": "user",
  "sender_id": "123456789",
  "sender_name": "An",
  "is_self": false,
  "content": { "type": "text", "text": "!ping" },
  "quote": null,
  "status": "sent",
  "sent_at": "2026-12-19T03:15:00Z"
}
```

`content.type` có thể là `text`, `image`, `file`, `sticker`, `link`, ... Bot nên bỏ qua các
loại không hiểu.

## Sự kiện realtime: `GET /v1/events` (WebSocket)

Mỗi khung là một object JSON có `type`:

| `type` | Trường |
|---|---|
| `hello` | `api_version`, `own_id`, `online` (khung đầu tiên) |
| `message.new` | `message`: tin lần đầu thấy trong kết nối này |
| `message.updated` | `message`: tin đã thấy nay đổi (trạng thái gửi, nội dung) |
| `message.confirmed` | `thread_id`, `local_id`, `message`: tin mình gửi đã được Zalo nhận, nay có id thật |
| `message.recalled` / `message.deleted` | `thread_id`, `message_id` |
| `reactions` | `thread_id`, `message_id`, `reactions` |
| `typing` | `thread_id`, `user_id` |
| `seen` | `thread_id`, `message_id`, `user_ids` |
| `connection` | `state`: `connecting` · `online` · `offline` · `kicked` |
| `conversations.changed` / `contacts.changed` | Nên đọc lại danh sách nếu bot cần |
| `logged_out` | Nhắn đã đăng xuất |
| `lagged` | `skipped`: bot đọc chậm nên bị bỏ lỡ một số sự kiện |

Lưu ý khi viết bot:

- **Bỏ qua tin `is_self: true`**, nếu không bot sẽ tự trả lời chính mình.
- Chỉ phản hồi `message.new`. Một tin có thể tới lại dưới dạng `message.updated`.
- Khi Nhắn khởi động lại, WebSocket bị đóng: bot nên tự kết nối lại sau vài giây.
- `connection: kicked` nghĩa là có Zalo Web khác vừa mở cùng tài khoản. Bot không nhận được
  tin mới cho tới khi Nhắn kết nối lại.

## Ví dụ: Node.js (≥ 18)

```js
// npm i ws
import WebSocket from "ws";

const BASE = "http://127.0.0.1:17890";
const headers = { Authorization: `Bearer ${process.env.NHAN_TOKEN}` };

async function reply(msg, text) {
  const r = await fetch(`${BASE}/v1/conversations/${msg.thread_id}/messages`, {
    method: "POST",
    headers: { ...headers, "Content-Type": "application/json" },
    body: JSON.stringify({ text, reply_to: msg.id }),
  });
  if (!r.ok) console.error("gửi lỗi:", r.status, await r.text());
}

function connect() {
  const ws = new WebSocket(`${BASE.replace("http", "ws")}/v1/events`, { headers });
  ws.on("message", async (data) => {
    const ev = JSON.parse(data);
    if (ev.type !== "message.new" || ev.message.is_self) return;
    const c = ev.message.content;
    if (c.type === "text" && c.text.trim() === "!ping") await reply(ev.message, "pong 🏓");
  });
  ws.on("close", () => setTimeout(connect, 3000));
  ws.on("error", (e) => console.error(e.message));
}
connect();
```

## Ví dụ: Python (≥ 3.10)

```python
# pip install websockets
import asyncio, json, os, urllib.request

BASE = "http://127.0.0.1:17890"
HEADERS = {"Authorization": f"Bearer {os.environ['NHAN_TOKEN']}"}

def reply(msg, text):
    body = json.dumps({"text": text, "reply_to": msg["id"]}).encode()
    req = urllib.request.Request(
        f"{BASE}/v1/conversations/{msg['thread_id']}/messages",
        data=body, method="POST",
        headers={**HEADERS, "Content-Type": "application/json"},
    )
    urllib.request.urlopen(req).read()

async def main():
    import websockets
    while True:
        try:
            async with websockets.connect(
                BASE.replace("http", "ws") + "/v1/events", additional_headers=HEADERS
            ) as ws:
                async for raw in ws:
                    ev = json.loads(raw)
                    if ev["type"] != "message.new" or ev["message"]["is_self"]:
                        continue
                    c = ev["message"]["content"]
                    if c["type"] == "text" and c["text"].strip() == "!ping":
                        await asyncio.to_thread(reply, ev["message"], "pong 🏓")
        except (OSError, websockets.ConnectionClosed):
            await asyncio.sleep(3)

asyncio.run(main())
```

## Thử nhanh bằng curl

```sh
curl -H "Authorization: Bearer $NHAN_TOKEN" http://127.0.0.1:17890/v1/me
curl -H "Authorization: Bearer $NHAN_TOKEN" http://127.0.0.1:17890/v1/conversations
```

Bot phải chạy trên cùng máy với Nhắn. Chế độ chạy không giao diện (cho server) chưa có.
