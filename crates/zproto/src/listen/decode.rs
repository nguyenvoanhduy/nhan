//! Frame → [`Event`] theo bảng `docs/protocol-notes.md` mục 5.4. Hàm thuần, không I/O.

use serde_json::Value;

use super::frame::Frame;
use crate::context::value_to_id;
use crate::crypto;
use crate::types::ThreadType;
use crate::types::event::{Delivered, Event, FriendEvent, GroupEvent, Reaction, Seen, Typing};
use crate::types::message::RawMessage;
use crate::{Error, Result};

/// Kết quả xử lý một frame.
#[derive(Debug)]
pub(crate) enum Action {
    /// Frame 1/1/1 chứa `key`: lưu cipher key, bắt đầu ping.
    CipherKey(String),
    /// cmd 3000: có phiên web khác → đóng (3000), không reconnect.
    Duplicate,
    /// Các event cần phát (có thể rỗng).
    Events(Vec<Event>),
}

/// Xử lý một frame nhị phân đã tách header.
pub(crate) fn handle_frame(frame: &Frame, cipher_key: Option<&str>, own_uid: &str) -> Action {
    let (version, cmd, sub) = (frame.version, frame.cmd, frame.sub_cmd);
    let parsed = match frame.json() {
        Ok(Some(v)) => v,
        Ok(None) => return Action::Events(Vec::new()),
        Err(e) => return Action::Events(vec![error(cmd, sub, e)]),
    };
    if (version, cmd, sub) == (1, 1, 1)
        && let Some(key) = parsed.get("key").and_then(Value::as_str)
    {
        return Action::CipherKey(key.to_owned());
    }
    if (version, cmd, sub) == (1, 3000, 0) {
        return Action::Duplicate;
    }
    let ctx = Ctx {
        cmd,
        sub,
        own_uid,
        cipher_key,
    };
    let result = match (version, cmd, sub) {
        // Trả lời ping (1/2/1) — không mang thông tin.
        (_, 2, _) => Ok(Vec::new()),
        (1, 501 | 551, 0) => ctx.messages(&parsed, ThreadType::User),
        (1, 521, 0) => ctx.messages(&parsed, ThreadType::Group),
        (1, 601, 0) => ctx.controls(&parsed),
        (_, 612, _) => ctx.reactions(&parsed),
        (_, 610 | 611, _) => ctx.old_reactions(&parsed),
        (_, 510, 1) => ctx.old_messages(&parsed, ThreadType::User),
        (_, 511, 1) => ctx.old_messages(&parsed, ThreadType::Group),
        (_, 602, 0) => ctx.typing(&parsed),
        (_, 502, 0) => ctx.seen_delivered(&parsed, ThreadType::User),
        (_, 522, 0) => ctx.seen_delivered(&parsed, ThreadType::Group),
        _ => Ok(vec![ctx.unknown(parsed)]),
    };
    Action::Events(result.unwrap_or_else(|e| vec![error(cmd, sub, e)]))
}

fn error(cmd: u16, sub_cmd: u8, e: Error) -> Event {
    Event::Error {
        cmd,
        sub_cmd,
        message: redact(&e.to_string()),
    }
}

/// Lỗi serde có thể trích giá trị (vd. `invalid type: string "nội dung tin"`) → thay mọi đoạn
/// trong ngoặc kép bằng `"…"` để thông báo lỗi không mang nội dung tin nhắn.
fn redact(msg: &str) -> String {
    let mut out = String::with_capacity(msg.len());
    let mut inside = false;
    for c in msg.chars() {
        if c == '"' {
            if inside {
                out.push('…');
            }
            out.push(c);
            inside = !inside;
        } else if !inside {
            out.push(c);
        }
    }
    out
}

fn decode_err(what: &str, e: impl std::fmt::Display) -> Error {
    Error::Decode(format!("{what}: {e}"))
}

/// Chuỗi JSON → parse; chuỗi toàn chữ số giữ nguyên (uid lớn không được thành số mất chính xác).
fn parse_lenient(v: Value) -> Value {
    match v {
        Value::String(s) => {
            let t = s.trim();
            if !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()) {
                Value::String(s)
            } else {
                serde_json::from_str(t).unwrap_or(Value::String(s))
            }
        }
        v => v,
    }
}

fn take_array(data: &mut Value, key: &str) -> Vec<Value> {
    match data.get_mut(key).map(Value::take) {
        Some(Value::Array(a)) => a,
        _ => Vec::new(),
    }
}

struct Ctx<'a> {
    cmd: u16,
    sub: u8,
    own_uid: &'a str,
    cipher_key: Option<&'a str>,
}

impl Ctx<'_> {
    /// `decodeEventData(parsed).data`.
    fn event_data(&self, parsed: &Value) -> Result<Value> {
        let data = parsed
            .get("data")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::Decode("event thiếu trường data (chuỗi)".into()))?;
        let encrypt = parsed
            .get("encrypt")
            .and_then(Value::as_u64)
            .ok_or_else(|| Error::Decode("event thiếu trường encrypt".into()))?;
        let encrypt = u8::try_from(encrypt)
            .map_err(|_| Error::Decode(format!("kiểu encrypt {encrypt} không hợp lệ")))?;
        let mut decoded = crypto::decode_event_data(encrypt, data, self.cipher_key)?;
        Ok(match decoded.get_mut("data") {
            Some(inner) => inner.take(),
            None => decoded,
        })
    }

    fn unknown(&self, parsed: Value) -> Event {
        let data = match self.event_data(&parsed) {
            Ok(d) => d,
            Err(_) => parsed,
        };
        Event::Unknown {
            cmd: self.cmd,
            sub_cmd: self.sub,
            data,
        }
    }

    fn parse_messages(&self, items: Vec<Value>, out: &mut Vec<Event>) -> Vec<RawMessage> {
        let mut msgs = Vec::with_capacity(items.len());
        for item in items {
            match serde_json::from_value::<RawMessage>(item) {
                Ok(m) => msgs.push(m),
                Err(e) => out.push(error(self.cmd, self.sub, decode_err("tin nhắn", e))),
            }
        }
        msgs
    }

    fn messages(&self, parsed: &Value, kind: ThreadType) -> Result<Vec<Event>> {
        let mut data = self.event_data(parsed)?;
        let key = match kind {
            ThreadType::User => "msgs",
            ThreadType::Group => "groupMsgs",
        };
        // Giữ đúng thứ tự tin (kể cả phần tử lỗi).
        Ok(take_array(&mut data, key)
            .into_iter()
            .map(|item| match serde_json::from_value::<RawMessage>(item) {
                Ok(msg) => match msg.undo() {
                    Some(undo) => Event::Undo {
                        thread_type: kind,
                        msg,
                        undo,
                    },
                    None => Event::Message {
                        thread_type: kind,
                        msg,
                    },
                },
                Err(e) => error(self.cmd, self.sub, decode_err("tin nhắn", e)),
            })
            .collect())
    }

    fn old_messages(&self, parsed: &Value, kind: ThreadType) -> Result<Vec<Event>> {
        let mut data = self.event_data(parsed)?;
        let key = match kind {
            ThreadType::User => "msgs",
            ThreadType::Group => "groupMsgs",
        };
        let mut out = Vec::new();
        let msgs = self.parse_messages(take_array(&mut data, key), &mut out);
        out.push(Event::OldMessages {
            thread_type: kind,
            msgs,
        });
        Ok(out)
    }

    fn parse_reactions(&self, items: Vec<Value>, out: &mut Vec<Event>) -> Vec<Reaction> {
        let mut list = Vec::with_capacity(items.len());
        for item in items {
            match Reaction::from_value(item) {
                Ok(r) => list.push(r),
                Err(e) => out.push(error(self.cmd, self.sub, decode_err("reaction", e))),
            }
        }
        list
    }

    fn reactions(&self, parsed: &Value) -> Result<Vec<Event>> {
        let mut data = self.event_data(parsed)?;
        let mut out = Vec::new();
        for (key, kind) in [
            ("reacts", ThreadType::User),
            ("reactGroups", ThreadType::Group),
        ] {
            for item in take_array(&mut data, key) {
                out.push(match Reaction::from_value(item) {
                    Ok(reaction) => Event::Reaction {
                        thread_type: kind,
                        reaction,
                    },
                    Err(e) => error(self.cmd, self.sub, decode_err("reaction", e)),
                });
            }
        }
        Ok(out)
    }

    fn old_reactions(&self, parsed: &Value) -> Result<Vec<Event>> {
        let mut data = self.event_data(parsed)?;
        let (key, kind) = if self.cmd == 611 {
            ("reactGroups", ThreadType::Group)
        } else {
            ("reacts", ThreadType::User)
        };
        let mut out = Vec::new();
        let reactions = self.parse_reactions(take_array(&mut data, key), &mut out);
        out.push(Event::OldReactions {
            thread_type: kind,
            reactions,
        });
        Ok(out)
    }

    fn typing(&self, parsed: &Value) -> Result<Vec<Event>> {
        let mut data = self.event_data(parsed)?;
        let mut out = Vec::new();
        for action in take_array(&mut data, "actions") {
            if action.get("act_type").and_then(Value::as_str) != Some("typing") {
                out.push(Event::Unknown {
                    cmd: self.cmd,
                    sub_cmd: self.sub,
                    data: action,
                });
                continue;
            }
            let act = action.get("act").and_then(Value::as_str).unwrap_or("");
            let raw = action.get("data").and_then(Value::as_str).unwrap_or("");
            match Typing::parse(act, raw) {
                Ok(Some(t)) => out.push(Event::Typing(t)),
                Ok(None) => out.push(Event::Unknown {
                    cmd: self.cmd,
                    sub_cmd: self.sub,
                    data: action,
                }),
                Err(e) => out.push(error(self.cmd, self.sub, decode_err("typing", e))),
            }
        }
        Ok(out)
    }

    fn seen_delivered(&self, parsed: &Value, kind: ThreadType) -> Result<Vec<Event>> {
        let mut data = self.event_data(parsed)?;
        let mut out = Vec::new();
        for item in take_array(&mut data, "delivereds") {
            match Delivered::from_value(kind, item, self.own_uid) {
                Ok(d) => out.push(Event::Delivered(d)),
                Err(e) => out.push(error(self.cmd, self.sub, decode_err("delivered", e))),
            }
        }
        let seen_key = match kind {
            ThreadType::User => "seens",
            ThreadType::Group => "groupSeens",
        };
        for item in take_array(&mut data, seen_key) {
            match Seen::from_value(kind, item, self.own_uid) {
                Ok(s) => out.push(Event::Seen(s)),
                Err(e) => out.push(error(self.cmd, self.sub, decode_err("seen", e))),
            }
        }
        Ok(out)
    }

    fn controls(&self, parsed: &Value) -> Result<Vec<Event>> {
        let mut data = self.event_data(parsed)?;
        let mut out = Vec::new();
        for control in take_array(&mut data, "controls") {
            if let Some(ev) = self.control(control) {
                out.push(ev);
            }
        }
        Ok(out)
    }

    fn control(&self, mut control: Value) -> Option<Event> {
        let content = control.get_mut("content").map(Value::take);
        let Some(mut content) = content.filter(Value::is_object) else {
            return Some(Event::Unknown {
                cmd: self.cmd,
                sub_cmd: self.sub,
                data: control,
            });
        };
        let act_type = content
            .get("act_type")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let act = content
            .get("act")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let data = parse_lenient(content.get_mut("data").map(Value::take).unwrap_or_default());
        match act_type.as_str() {
            "file_done" => Some(Event::FileDone {
                file_id: content
                    .get("fileId")
                    .and_then(value_to_id)
                    .unwrap_or_default(),
                file_url: data
                    .get("url")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            }),
            // Zalo gửi cả join lẫn join_reject khi duyệt yêu cầu vào nhóm → bỏ join_reject.
            "group" if act == "join_reject" => None,
            "group" => Some(Event::Group(GroupEvent::new(&act, data, self.own_uid))),
            // Lời mời kết bạn đến cả dạng `req` và `req_v2` → bỏ `req`.
            "fr" if act == "req" => None,
            "fr" => Some(Event::Friend(FriendEvent::new(&act, data, self.own_uid))),
            "transfer_sync2" => Some(Event::SyncAction {
                act,
                data: if data.is_null() {
                    Value::Object(Default::default())
                } else {
                    data
                },
            }),
            _ => {
                // Trả lại nguyên control để không mất thông tin.
                content["data"] = data;
                control["content"] = content;
                Some(Event::Unknown {
                    cmd: self.cmd,
                    sub_cmd: self.sub,
                    data: control,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use base64::Engine;
    use serde_json::json;

    use super::*;
    use crate::types::event::{FriendEventKind, GroupEventKind};

    const ME: &str = "555";

    /// Frame với payload `{"data": JSON(inner), "encrypt": 0}`.
    fn plain(cmd: u16, sub: u8, inner: Value) -> Frame {
        let payload =
            json!({"data": json!({"data": inner, "error_code": 0}).to_string(), "encrypt": 0});
        Frame::new(1, cmd, sub, &payload)
    }

    /// Frame với payload `encrypt: 1` (base64(zlib(JSON))).
    fn zipped(cmd: u16, sub: u8, inner: Value) -> Frame {
        let text = json!({"data": inner, "error_code": 0}).to_string();
        let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(text.as_bytes()).unwrap();
        let b64 = base64::engine::general_purpose::STANDARD.encode(enc.finish().unwrap());
        Frame::new(1, cmd, sub, &json!({"data": b64, "encrypt": 1}))
    }

    fn events(frame: &Frame) -> Vec<Event> {
        match handle_frame(frame, None, ME) {
            Action::Events(e) => e,
            other => panic!("không mong đợi {other:?}"),
        }
    }

    fn mk(uid_from: &str, id_to: &str, content: Value) -> Value {
        json!({"msgId": "100", "cliMsgId": "99", "msgType": "webchat", "uidFrom": uid_from,
               "idTo": id_to, "ts": "1700000000000", "content": content})
    }

    #[test]
    fn cipher_key_and_duplicate() {
        let f = Frame::new(1, 1, 1, &json!({"key": "a2V5"}));
        assert!(matches!(handle_frame(&f, None, ME), Action::CipherKey(k) if k == "a2V5"));
        let f = Frame::new(1, 3000, 0, &json!({}));
        assert!(matches!(handle_frame(&f, None, ME), Action::Duplicate));
        // payload rỗng → bỏ qua; ping trả lời → bỏ qua
        assert!(events(&Frame::decode(&[1, 0xF5, 0x01, 0]).unwrap()).is_empty());
        assert!(events(&Frame::new(1, 2, 1, &json!({"eventId": 1}))).is_empty());
    }

    #[test]
    fn user_messages_and_undo() {
        let f = plain(
            501,
            0,
            json!({"msgs": [
                mk("42", "0", json!("chào")),
                mk("0", "42", json!({"globalMsgId": "7", "cliMsgId": "6", "deleteMsg": 1})),
                "rác"
            ]}),
        );
        let ev = events(&f);
        assert_eq!(ev.len(), 3);
        let Event::Message { thread_type, msg } = &ev[0] else {
            panic!("{:?}", ev[0])
        };
        assert_eq!(*thread_type, ThreadType::User);
        assert_eq!(msg.text(), Some("chào"));
        assert_eq!(msg.thread_id(ThreadType::User, ME), "42");
        let Event::Undo { msg, undo, .. } = &ev[1] else {
            panic!("{:?}", ev[1])
        };
        assert!(msg.is_self(ME), "giữ event self");
        assert_eq!(undo.global_msg_id, "7");
        assert!(matches!(ev[2], Event::Error { cmd: 501, .. }));
        // 551 xử lý như 501, kèm nén zlib (encrypt 1)
        let ev = events(&zipped(
            551,
            0,
            json!({"msgs": [mk("42", "0", json!("x"))]}),
        ));
        assert!(matches!(
            &ev[..],
            [Event::Message {
                thread_type: ThreadType::User,
                ..
            }]
        ));
    }

    #[test]
    fn group_messages() {
        let ev = events(&zipped(
            521,
            0,
            json!({"groupMsgs": [mk("42", "9001", json!("hi")),
                                 mk("42", "9001", json!({"globalMsgId": 1, "deleteMsg": 1}))]}),
        ));
        assert!(
            matches!(&ev[0], Event::Message { thread_type: ThreadType::Group, msg } if msg.id_to == "9001")
        );
        assert!(matches!(
            &ev[1],
            Event::Undo {
                thread_type: ThreadType::Group,
                ..
            }
        ));
    }

    #[test]
    fn old_messages() {
        let ev = events(&plain(510, 1, json!({"msgs": [mk("42", "0", json!("a"))]})));
        assert!(
            matches!(&ev[..], [Event::OldMessages { thread_type: ThreadType::User, msgs }] if msgs.len() == 1)
        );
        let ev = events(&plain(511, 1, json!({"groupMsgs": []})));
        assert!(
            matches!(&ev[..], [Event::OldMessages { thread_type: ThreadType::Group, msgs }] if msgs.is_empty())
        );
    }

    #[test]
    fn reactions() {
        let content = r#"{"rMsg":[{"gMsgID":"77","cMsgID":"66","msgType":1}],"rIcon":"/-strong","rType":3,"source":6}"#;
        let r = json!({"msgId": "1", "uidFrom": "42", "idTo": "0", "content": content, "ts": "1"});
        let g =
            json!({"msgId": "2", "uidFrom": "0", "idTo": "9001", "content": content, "ts": "1"});
        let ev = events(&plain(612, 0, json!({"reacts": [r], "reactGroups": [g]})));
        assert_eq!(ev.len(), 2);
        let Event::Reaction {
            thread_type,
            reaction,
        } = &ev[0]
        else {
            panic!()
        };
        assert_eq!(*thread_type, ThreadType::User);
        assert_eq!(reaction.content.r_icon, "/-strong");
        assert_eq!(reaction.thread_id(ThreadType::User, ME), "42");
        let Event::Reaction {
            thread_type,
            reaction,
        } = &ev[1]
        else {
            panic!()
        };
        assert_eq!(*thread_type, ThreadType::Group);
        assert!(reaction.is_self(ME));
        // 610/611: content có thể là object hoặc chuỗi
        let old = json!({"msgId": "3", "uidFrom": "42", "idTo": "0",
                         "content": {"rMsg": [], "rIcon": ":>", "rType": 1, "source": 6}});
        let ev = events(&plain(611, 1, json!({"reactGroups": [old, g]})));
        assert!(
            matches!(&ev[..], [Event::OldReactions { thread_type: ThreadType::Group, reactions }]
            if reactions.len() == 2 && reactions[0].content.r_icon == ":>")
        );
    }

    #[test]
    fn typing() {
        let ev = events(&plain(
            602,
            0,
            json!({"actions": [
                {"act_type": "typing", "act": "typing", "data": "\"uid\":\"42\",\"ts\":\"1\",\"isPC\":1"},
                {"act_type": "typing", "act": "gtyping", "data": "\"uid\":\"42\",\"ts\":\"1\",\"isPC\":0,\"gid\":\"9001\""},
                {"act_type": "typing", "act": "typing", "data": "hỏng"},
                {"act_type": "khac", "act": "x"}
            ]}),
        ));
        assert!(
            matches!(&ev[0], Event::Typing(t) if t.thread_type == ThreadType::User && t.thread_id == "42" && t.is_pc)
        );
        assert!(
            matches!(&ev[1], Event::Typing(t) if t.thread_type == ThreadType::Group && t.thread_id == "9001")
        );
        assert!(matches!(&ev[2], Event::Error { cmd: 602, .. }));
        assert!(matches!(&ev[3], Event::Unknown { cmd: 602, .. }));
    }

    #[test]
    fn seen_delivered() {
        let ev = events(&plain(
            502,
            0,
            json!({"delivereds": [{"msgId": "1", "seen": 0, "deliveredUids": ["42"], "seenUids": [], "realMsgId": "2", "mSTs": 5}],
                   "seens": [{"idTo": "42", "msgId": "1", "realMsgId": "2"}]}),
        ));
        assert!(matches!(&ev[0], Event::Delivered(d) if d.thread_id == "42" && !d.seen));
        assert!(
            matches!(&ev[1], Event::Seen(s) if s.thread_id == "42" && s.thread_type == ThreadType::User)
        );
        let ev = events(&plain(
            522,
            0,
            json!({"delivereds": [{"msgId": "1", "groupId": "9001", "deliveredUids": [ME]}],
                   "groupSeens": [{"msgId": "1", "groupId": "9001", "seenUids": ["42"]}]}),
        ));
        assert!(matches!(&ev[0], Event::Delivered(d) if d.thread_id == "9001" && d.is_self));
        assert!(matches!(&ev[1], Event::Seen(s) if s.thread_id == "9001" && !s.is_self));
    }

    #[test]
    fn controls() {
        let group_data =
            json!({"groupId": "9001", "sourceId": ME, "updateMembers": []}).to_string();
        let ev = events(&plain(
            601,
            0,
            json!({"controls": [
                {"content": {"act_type": "file_done", "fileId": 123, "data": {"url": "https://f/x"}}},
                {"content": {"act_type": "group", "act": "join_reject", "data": "{}"}},
                {"content": {"act_type": "group", "act": "update", "data": group_data}},
                {"content": {"act_type": "fr", "act": "req", "data": "{}"}},
                {"content": {"act_type": "fr", "act": "add", "data": "1234567890123456789012"}},
                {"content": {"act_type": "transfer_sync2", "act": "start", "data": null}},
                {"content": {"act_type": "moi", "act": "x", "data": "{\"a\":1}"}},
                {"khong_co_content": true}
            ]}),
        ));
        assert_eq!(ev.len(), 6, "{ev:?}");
        assert!(
            matches!(&ev[0], Event::FileDone { file_id, file_url } if file_id == "123" && file_url == "https://f/x")
        );
        assert!(
            matches!(&ev[1], Event::Group(g) if g.kind == GroupEventKind::Update && g.thread_id == "9001" && g.is_self)
        );
        assert!(
            matches!(&ev[2], Event::Friend(f) if f.kind == FriendEventKind::Add && f.thread_id == "1234567890123456789012")
        );
        assert!(
            matches!(&ev[3], Event::SyncAction { act, data } if act == "start" && data.is_object())
        );
        assert!(
            matches!(&ev[4], Event::Unknown { cmd: 601, data, .. } if data["content"]["data"]["a"] == 1)
        );
        assert!(matches!(&ev[5], Event::Unknown { cmd: 601, .. }));
    }

    #[test]
    fn unknown_and_errors() {
        // cmd lạ: data được giải mã nếu có thể
        let ev = events(&plain(9999, 3, json!({"x": 1})));
        assert!(
            matches!(&ev[..], [Event::Unknown { cmd: 9999, sub_cmd: 3, data }] if data["x"] == 1)
        );
        // cmd lạ không theo dạng {data, encrypt}: giữ JSON thô
        let ev = events(&Frame::new(1, 7, 0, &json!({"hello": true})));
        assert!(matches!(&ev[..], [Event::Unknown { cmd: 7, data, .. }] if data["hello"] == true));
        // encrypt 2 nhưng chưa có cipher key → lỗi, không panic
        let f = Frame::new(1, 501, 0, &json!({"data": "AAAA", "encrypt": 2}));
        assert!(matches!(&events(&f)[..], [Event::Error { cmd: 501, .. }]));
        // payload hỏng
        let f = Frame::decode(&[1, 0xF5, 0x01, 0, b'{']).unwrap();
        assert!(matches!(&events(&f)[..], [Event::Error { cmd: 501, .. }]));
        // thiếu encrypt
        let f = Frame::new(1, 521, 0, &json!({"data": "{}"}));
        assert!(matches!(&events(&f)[..], [Event::Error { cmd: 521, .. }]));
    }

    #[test]
    fn encrypted_vector_from_zca_js() {
        let v: Value = serde_json::from_str(include_str!("../../tests/vectors.json")).unwrap();
        let key = v["ws_event"]["cipher_key"].as_str().unwrap();
        for case in v["ws_event"]["cases"].as_array().unwrap() {
            let f = Frame::new(
                1,
                501,
                0,
                &json!({"data": case["data"], "encrypt": case["encrypt"]}),
            );
            let Action::Events(ev) = handle_frame(&f, Some(key), ME) else {
                panic!()
            };
            assert!(
                matches!(&ev[..], [Event::Message { msg, .. }] if msg.msg_id == "7700000000000000001"),
                "encrypt {}: {ev:?}",
                case["encrypt"]
            );
        }
    }

    #[test]
    fn errors_do_not_leak_content() {
        let f = plain(
            501,
            0,
            json!({"msgs": [{"msgId": "1", "status": "bí mật"}]}),
        );
        let ev = events(&f);
        let [Event::Error { message, .. }] = &ev[..] else {
            panic!("{ev:?}")
        };
        assert!(!message.contains("bí mật"), "{message}");
        assert_eq!(redact(r#"a "x" b "yz" c"#), r#"a "…" b "…" c"#);
    }

    #[test]
    fn lenient_parse_keeps_big_ids() {
        assert_eq!(
            parse_lenient(json!("98765432109876543210")),
            json!("98765432109876543210")
        );
        assert_eq!(parse_lenient(json!("{\"a\":1}")), json!({"a": 1}));
        assert_eq!(
            parse_lenient(json!("không phải json")),
            json!("không phải json")
        );
        assert_eq!(parse_lenient(json!(5)), json!(5));
    }
}
