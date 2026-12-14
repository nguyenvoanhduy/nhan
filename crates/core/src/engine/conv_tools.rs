//! Phase 6.7: tiện ích hội thoại — xoá hội thoại, đánh dấu chưa đọc, lưu trữ, ẩn trò chuyện bằng
//! mã PIN, tin tự xoá, tắt thông báo có hạn, tin nhắn nhanh, xem trước / gửi link, lời mời vào
//! nhóm, vào nhóm bằng link, từ chối / thu hồi lời mời kết bạn, nhắc hẹn.
//!
//! Thao tác thay đổi đều qua giới hạn tốc độ: thao tác trên hội thoại (và tin nhắn nhanh, nhắc
//! hẹn) dùng chung khoá [`CONV_ACTION_LIMIT_KEY`]; nhóm dùng `GROUP_ACTION_LIMIT_KEY`; lời mời
//! kết bạn dùng `FRIEND_REQUEST_LIMIT_KEY`; gửi link theo hội thoại như gửi tin.
//!
//! Mã PIN trò chuyện ẩn: Zalo lưu MD5 hex của PIN 4 số; Nhắn giữ hash này **trong bộ nhớ**
//! (lấy lúc đồng bộ hoặc lúc đặt PIN) để kiểm tra PIN không cần mạng. Không ghi đĩa, không log.

use std::time::{Duration, Instant};

use shared::model::{
    Content, GroupInvite, GroupLinkInfo, LinkPreview, Message, MuteFor, NewReminder, QuickMessage,
    ReminderItem, ThreadKind, User,
};
use time::{OffsetDateTime, UtcOffset};
use zproto::Zalo;
use zproto::api::{ALREADY_MEMBER, ChatLastMessage, JOIN_LINK_NEEDS_APPROVAL, ReminderOptions};
use zproto::types::conv::{LinkData, chat_ttl, is_valid_pin, validate_pin};
use zproto::types::misc::{MuteAction, MuteDuration};

use super::{
    Core, FRIEND_REQUEST_LIMIT_KEY, GROUP_ACTION_LIMIT_KEY, ensure_thread, lock, now, now_ms,
    pending_message,
};
use crate::bus::AppEvent;
use crate::mapping;
use crate::{Error, Result};

/// Khoá giới hạn tốc độ chung cho thao tác trên hội thoại (xoá, đánh dấu, lưu trữ, ẩn, PIN,
/// tin tự xoá, tắt thông báo có hạn), tin nhắn nhanh và nhắc hẹn.
pub(super) const CONV_ACTION_LIMIT_KEY: &str = "conv-action";

/// Giữ kết quả `parseLink` bao lâu.
const LINK_CACHE_TTL: Duration = Duration::from_secs(10 * 60);
/// Số URL giữ trong cache xem trước link.
const LINK_CACHE_CAP: usize = 64;
/// Số trang lời mời vào nhóm tối đa mỗi lần xem (12 lời mời/trang).
const INVITE_PAGES: u32 = 5;
/// Số nhắc hẹn mỗi lần xem.
const REMINDER_COUNT: u32 = 50;
/// Mã lỗi `getListReminder` 1-1 thấy khi live với hội thoại chưa có nhắc hẹn (chưa rõ nghĩa).
const REMINDER_LIST_EMPTY_CODE: i64 = -1;
/// Độ dài tối đa (ký tự) tiêu đề nhắc hẹn / nội dung tin nhắn nhanh mà Nhắn cho nhập.
const MAX_TITLE_CHARS: usize = 500;
/// Độ dài tối đa từ khoá tin nhắn nhanh.
const MAX_KEYWORD_CHARS: usize = 32;

/// Một mục cache `parseLink` (`None` = Zalo không có thông tin cho URL này).
pub(super) struct CachedLink {
    at: Instant,
    data: Option<LinkData>,
}

/// Giờ địa phương; không lấy được (vd Unix đa luồng) thì dùng giờ Việt Nam (UTC+7).
fn local_now() -> OffsetDateTime {
    OffsetDateTime::now_local().unwrap_or_else(|_| {
        let vn = UtcOffset::from_hms(7, 0, 0).unwrap_or(UtcOffset::UTC);
        OffsetDateTime::now_utc().to_offset(vn)
    })
}

/// Số giây từ `now` tới 8 giờ sáng kế tiếp (hôm nay nếu chưa tới 8 giờ, ngược lại ngày mai) —
/// như `MuteDuration.UNTIL_8AM` của zca-js.
pub(super) fn seconds_until_8am(now: OffsetDateTime) -> i64 {
    let today_8 = now.replace_time(time::Time::from_hms(8, 0, 0).unwrap_or(time::Time::MIDNIGHT));
    let target = if now.hour() >= 8 {
        today_8 + time::Duration::days(1)
    } else {
        today_8
    };
    (target - now).whole_seconds().max(60)
}

/// URL http(s) hợp lệ để xem trước.
fn normalize_url(url: &str) -> Option<String> {
    let u = url.trim();
    let lower = u.to_ascii_lowercase();
    ((lower.starts_with("http://") || lower.starts_with("https://"))
        && u.len() > "https://".len()
        && !u.chars().any(char::is_whitespace))
    .then(|| u.to_owned())
}

/// Từ khoá tin nhắn nhanh: bỏ "/" đầu và khoảng trắng hai đầu.
fn normalize_keyword(keyword: &str) -> String {
    keyword.trim().trim_start_matches('/').trim().to_owned()
}

impl Core {
    // ============================================================ đồng bộ

    /// Đồng bộ cờ hội thoại, tắt thông báo, tin nhắn nhanh (gọi trong `sync_all`). Lỗi từng phần
    /// chỉ ghi log, phần đó giữ dữ liệu cũ.
    pub(super) async fn sync_conversation_flags(&self, zalo: &Zalo) {
        match zalo.get_unread_marks().await {
            Ok(m) => {
                let ids: Vec<String> = m.threads().into_iter().map(|(_, id)| id).collect();
                if let Err(e) = self.with_store(|s| s.replace_marked_unread(&ids)) {
                    tracing::warn!("lưu đánh dấu chưa đọc lỗi: {e}");
                }
            }
            Err(e) => tracing::warn!("không lấy được đánh dấu chưa đọc: {e}"),
        }
        match zalo.get_archived_chat_list().await {
            Ok(a) => {
                let ids: Vec<String> = a.threads().into_iter().map(|(_, id)| id).collect();
                if let Err(e) = self.with_store(|s| s.replace_archived(&ids)) {
                    tracing::warn!("lưu hội thoại lưu trữ lỗi: {e}");
                }
            }
            Err(e) => tracing::warn!("không lấy được hội thoại lưu trữ: {e}"),
        }
        match zalo.get_hidden_conversations().await {
            Ok(h) => {
                *lock(&self.inner.hidden_pin) = h.pin_set().then(|| h.pin.trim().to_owned());
                let ids: Vec<String> = h.thread_list().into_iter().map(|(_, id)| id).collect();
                if let Err(e) = self.with_store(|s| s.replace_hidden(&ids)) {
                    tracing::warn!("lưu hội thoại ẩn lỗi: {e}");
                }
            }
            Err(e) => tracing::warn!("không lấy được hội thoại ẩn: {e}"),
        }
        match zalo.get_auto_delete_chat().await {
            Ok(a) => {
                let items: Vec<(String, u64)> = a
                    .threads()
                    .into_iter()
                    .filter_map(|(_, id, ttl)| Some((id, u64::try_from(ttl).ok()?)))
                    .collect();
                if let Err(e) = self.with_store(|s| s.replace_auto_delete(&items)) {
                    tracing::warn!("lưu tin tự xoá lỗi: {e}");
                }
            }
            Err(e) => tracing::warn!("không lấy được thiết lập tin tự xoá: {e}"),
        }
        match zalo.get_mute().await {
            Ok(m) => {
                let now = now_ms();
                let items: Vec<_> = m
                    .entries()
                    .filter_map(|(t, e)| match e.until_ms() {
                        // Đã hết hạn → không còn tắt.
                        Some(u) if u <= now => None,
                        Some(u) => Some((
                            e.id.clone(),
                            mapping::thread_kind(t),
                            Some(mapping::timestamp_from_ms(u)),
                        )),
                        None => Some((e.id.clone(), mapping::thread_kind(t), None)),
                    })
                    .collect();
                if let Err(e) = self.with_store(|s| s.replace_mutes(&items)) {
                    tracing::warn!("lưu tắt thông báo lỗi: {e}");
                }
            }
            Err(e) => tracing::warn!("không lấy được danh sách tắt thông báo: {e}"),
        }
        if let Err(e) = self.refresh_quick_messages_with(zalo).await {
            tracing::warn!("không lấy được tin nhắn nhanh: {e}");
        }
    }

    /// Mở / báo đã xem hội thoại đang "đánh dấu chưa đọc" → bỏ dấu trên máy và báo máy chủ ở
    /// nền (lỗi chỉ ghi log). Trả `true` nếu có bỏ dấu.
    pub(super) fn unmark_unread_on_open(&self, thread_id: &str) -> Result<bool> {
        if !self.with_store(|s| s.is_marked_unread(thread_id))? {
            return Ok(false);
        }
        let kind = self
            .with_store(|s| s.thread_meta(thread_id))?
            .map_or(ThreadKind::User, |m| m.kind);
        self.with_store(|s| s.set_marked_unread(thread_id, false))?;
        if let (Ok(zalo), Ok(rt)) = (self.zalo(), tokio::runtime::Handle::try_current()) {
            let id = thread_id.to_owned();
            rt.spawn(async move {
                if let Err(e) = zalo
                    .set_unread_mark(&id, mapping::thread_type(kind), false)
                    .await
                {
                    tracing::warn!("bỏ đánh dấu chưa đọc trên máy chủ lỗi: {e}");
                }
            });
        }
        Ok(true)
    }

    // ============================================================ cờ hội thoại

    /// Xoá hội thoại ở phía mình (`deleteChat`, mọi tin tới tin mới nhất đã gửi). Trên máy: xoá
    /// tin, hội thoại biến khỏi danh sách tới khi có tin mới; người dùng / nhóm vẫn giữ.
    pub async fn delete_conversation(&self, thread_id: &str, kind: ThreadKind) -> Result<()> {
        let zalo = self.zalo()?;
        let uid = zalo.own_id().to_owned();
        let msgs = self.with_store(|s| s.messages(thread_id, None, 50))?;
        let last = msgs.iter().rev().find(|m| {
            m.status == shared::model::SendStatus::Sent
                && !m.id.starts_with("local-")
                && !m.id.is_empty()
        });
        self.inner.limiter.acquire(CONV_ACTION_LIMIT_KEY).await;
        if let Some(m) = last {
            let conver = ChatLastMessage {
                owner_id: if m.is_self {
                    uid.clone()
                } else {
                    m.sender_id.clone()
                },
                cli_msg_id: m.client_id.clone(),
                global_msg_id: m.id.clone(),
            };
            zalo.delete_chat(&conver, thread_id, mapping::thread_type(kind))
                .await?;
        }
        self.with_store(|s| s.clear_conversation(thread_id, now()))?;
        self.emit(AppEvent::ConversationsChanged);
        Ok(())
    }

    /// Đánh dấu / bỏ đánh dấu chưa đọc (`addUnreadMark` / `removeUnreadMark`).
    pub async fn set_marked_unread(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        marked: bool,
    ) -> Result<()> {
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(CONV_ACTION_LIMIT_KEY).await;
        zalo.set_unread_mark(thread_id, mapping::thread_type(kind), marked)
            .await?;
        self.with_store(|s| {
            ensure_thread(s, thread_id, kind)?;
            s.set_marked_unread(thread_id, marked)
        })?;
        self.emit(AppEvent::ConversationsChanged);
        Ok(())
    }

    /// Lưu trữ / bỏ lưu trữ (`updateArchivedChatList`).
    pub async fn set_archived(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        archived: bool,
    ) -> Result<()> {
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(CONV_ACTION_LIMIT_KEY).await;
        zalo.update_archived_chat_list(archived, thread_id, mapping::thread_type(kind))
            .await?;
        self.with_store(|s| {
            ensure_thread(s, thread_id, kind)?;
            s.set_archived(thread_id, archived)
        })?;
        self.emit(AppEvent::ConversationsChanged);
        Ok(())
    }

    /// Ẩn / bỏ ẩn hội thoại (`setHiddenConversations`). Ẩn cần đã đặt mã PIN.
    pub async fn set_hidden(&self, thread_id: &str, kind: ThreadKind, hidden: bool) -> Result<()> {
        if hidden && !self.hidden_pin_set() {
            return Err(Error::Data(
                "hãy đặt mã PIN cho trò chuyện ẩn trước khi ẩn hội thoại".into(),
            ));
        }
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(CONV_ACTION_LIMIT_KEY).await;
        zalo.set_hidden_conversations(hidden, &[thread_id], mapping::thread_type(kind))
            .await?;
        self.with_store(|s| {
            ensure_thread(s, thread_id, kind)?;
            s.set_hidden(thread_id, hidden)
        })?;
        self.emit(AppEvent::ConversationsChanged);
        Ok(())
    }

    /// Đã có mã PIN trò chuyện ẩn (biết từ lần đồng bộ / lần đặt gần nhất).
    pub fn hidden_pin_set(&self) -> bool {
        lock(&self.inner.hidden_pin).is_some()
    }

    /// Đặt / đổi mã PIN 4 số (`updateHiddenConversPin`). Không log mã PIN.
    pub async fn set_hidden_pin(&self, pin: &str) -> Result<()> {
        if !is_valid_pin(pin) {
            return Err(Error::Data("mã PIN phải gồm đúng 4 chữ số".into()));
        }
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(CONV_ACTION_LIMIT_KEY).await;
        zalo.update_hidden_convers_pin(pin).await?;
        *lock(&self.inner.hidden_pin) = Some(zproto::types::conv::pin_hash(pin));
        self.emit(AppEvent::ConversationsChanged);
        Ok(())
    }

    /// Xoá mã PIN (`resetHiddenConversPin`): Zalo bỏ ẩn mọi hội thoại.
    pub async fn reset_hidden_pin(&self) -> Result<()> {
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(CONV_ACTION_LIMIT_KEY).await;
        zalo.reset_hidden_convers_pin().await?;
        *lock(&self.inner.hidden_pin) = None;
        self.with_store(|s| s.replace_hidden(&[]))?;
        self.emit(AppEvent::ConversationsChanged);
        Ok(())
    }

    /// Kiểm tra mã PIN trên máy (so MD5 với hash đã biết). Chưa có PIN → `false`.
    pub fn verify_hidden_pin(&self, pin: &str) -> bool {
        lock(&self.inner.hidden_pin)
            .as_deref()
            .is_some_and(|hash| validate_pin(hash, pin))
    }

    /// Tin tự xoá (`updateAutoDeleteChat`): `ttl_ms` ∈ {1, 7, 14 ngày}; `None` = tắt.
    pub async fn set_auto_delete(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        ttl_ms: Option<u64>,
    ) -> Result<()> {
        let ttl = match ttl_ms.filter(|t| *t > 0) {
            None => chat_ttl::NO_DELETE,
            Some(t) => i64::try_from(t)
                .ok()
                .filter(|t| chat_ttl::is_valid(*t))
                .ok_or_else(|| {
                    Error::Data("thời gian tự xoá chỉ được 1 ngày, 7 ngày hoặc 14 ngày".into())
                })?,
        };
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(CONV_ACTION_LIMIT_KEY).await;
        zalo.update_auto_delete_chat(ttl, thread_id, mapping::thread_type(kind))
            .await?;
        self.with_store(|s| {
            ensure_thread(s, thread_id, kind)?;
            s.set_auto_delete(thread_id, ttl_ms.filter(|t| *t > 0))
        })?;
        self.emit(AppEvent::ConversationsChanged);
        Ok(())
    }

    /// Tắt thông báo trong một khoảng (`setMute`). Bật lại bằng `set_muted(.., false)`.
    pub async fn mute_for(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        duration: MuteFor,
    ) -> Result<()> {
        let secs = match duration {
            MuteFor::OneHour => Some(3600),
            MuteFor::FourHours => Some(14_400),
            MuteFor::Until8Am => Some(seconds_until_8am(local_now())),
            MuteFor::Forever => None,
        };
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(CONV_ACTION_LIMIT_KEY).await;
        let d = secs.map_or(MuteDuration::Forever, MuteDuration::Seconds);
        zalo.set_mute(thread_id, mapping::thread_type(kind), MuteAction::Mute, d)
            .await?;
        let until = secs.map(|s| mapping::timestamp_from_ms(now_ms() + s * 1000));
        self.with_store(|s| {
            ensure_thread(s, thread_id, kind)?;
            s.set_muted(thread_id, true)?;
            s.set_muted_until(thread_id, until)
        })?;
        self.emit(AppEvent::ConversationsChanged);
        Ok(())
    }

    // ============================================================ tin nhắn nhanh

    /// Tin nhắn nhanh đã đồng bộ (sắp theo từ khoá).
    pub fn quick_messages(&self) -> Result<Vec<QuickMessage>> {
        let mut items = self.with_store(|s| s.quick_messages())?;
        items.sort_by_key(|q| q.keyword.to_lowercase());
        Ok(items)
    }

    /// Tải lại tin nhắn nhanh từ máy chủ.
    pub async fn refresh_quick_messages(&self) -> Result<()> {
        let zalo = self.zalo()?;
        self.refresh_quick_messages_with(&zalo).await
    }

    async fn refresh_quick_messages_with(&self, zalo: &Zalo) -> Result<()> {
        let list = zalo.get_quick_message_list().await?;
        let items: Vec<QuickMessage> = list
            .items
            .iter()
            .filter_map(mapping::quick_message_from_raw)
            .collect();
        self.with_store(|s| s.save_quick_messages(&items))
    }

    /// Thêm (`id = None`) hoặc sửa tin nhắn nhanh. Từ khoá bỏ "/" đầu; không trùng từ khoá khác.
    pub async fn save_quick_message(
        &self,
        id: Option<i64>,
        keyword: &str,
        text: &str,
    ) -> Result<()> {
        let keyword = normalize_keyword(keyword);
        let text = text.trim();
        if keyword.is_empty() || keyword.chars().any(char::is_whitespace) {
            return Err(Error::Data(
                "từ khoá không được trống và không có khoảng trắng".into(),
            ));
        }
        if keyword.chars().count() > MAX_KEYWORD_CHARS {
            return Err(Error::Data(format!(
                "từ khoá tối đa {MAX_KEYWORD_CHARS} ký tự"
            )));
        }
        if text.is_empty() || text.chars().count() > MAX_TITLE_CHARS {
            return Err(Error::Data(format!(
                "nội dung tin nhắn nhanh phải có từ 1 tới {MAX_TITLE_CHARS} ký tự"
            )));
        }
        let existing = self.with_store(|s| s.quick_messages())?;
        if existing
            .iter()
            .any(|q| Some(q.id) != id && q.keyword.to_lowercase() == keyword.to_lowercase())
        {
            return Err(Error::Data(format!("đã có tin nhắn nhanh \"/{keyword}\"")));
        }
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(CONV_ACTION_LIMIT_KEY).await;
        let saved = match id {
            None => zalo.add_quick_message(&keyword, text).await?,
            Some(id) => zalo.update_quick_message(id, &keyword, text).await?,
        };
        if let Err(e) = self.refresh_quick_messages_with(&zalo).await {
            tracing::warn!("tải lại tin nhắn nhanh lỗi, sửa tạm trên máy: {e}");
            let mut items = existing;
            if let Some(q) = mapping::quick_message_from_raw(&saved.item) {
                items.retain(|x| x.id != q.id && Some(x.id) != id);
                items.push(q);
            }
            self.with_store(|s| s.save_quick_messages(&items))?;
        }
        Ok(())
    }

    /// Xoá tin nhắn nhanh.
    pub async fn remove_quick_message(&self, id: i64) -> Result<()> {
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(CONV_ACTION_LIMIT_KEY).await;
        zalo.remove_quick_message(&[id]).await?;
        self.with_store(|s| {
            let mut items = s.quick_messages()?;
            items.retain(|q| q.id != id);
            s.save_quick_messages(&items)
        })
    }

    // ============================================================ link

    /// `parseLink` có cache. `Ok(None)` = Zalo không có thông tin (kể cả lỗi API của Zalo).
    async fn parsed_link(&self, url: &str) -> Result<Option<LinkData>> {
        {
            let cache = lock(&self.inner.link_cache);
            if let Some(c) = cache.get(url)
                && c.at.elapsed() < LINK_CACHE_TTL
            {
                return Ok(c.data.clone());
            }
        }
        let zalo = self.zalo()?;
        let data = match zalo.parse_link(url).await {
            Ok(p) => Some(p.data),
            Err(e @ zproto::Error::Http(_)) => return Err(e.into()),
            Err(e) => {
                tracing::debug!("parseLink không có kết quả: {e}");
                None
            }
        };
        let mut cache = lock(&self.inner.link_cache);
        cache.retain(|_, c| c.at.elapsed() < LINK_CACHE_TTL);
        if cache.len() >= LINK_CACHE_CAP
            && let Some(oldest) = cache
                .iter()
                .min_by_key(|(_, c)| c.at)
                .map(|(k, _)| k.clone())
        {
            cache.remove(&oldest);
        }
        cache.insert(
            url.to_owned(),
            CachedLink {
                at: Instant::now(),
                data: data.clone(),
            },
        );
        Ok(data)
    }

    /// Xem trước link (khi soạn tin). URL không phải http(s) → `None`.
    pub async fn link_preview(&self, url: &str) -> Result<Option<LinkPreview>> {
        let Some(url) = normalize_url(url) else {
            return Ok(None);
        };
        Ok(self
            .parsed_link(&url)
            .await?
            .and_then(|d| mapping::link_preview_from_raw(&url, &d)))
    }

    /// Gửi link dạng thẻ xem trước (`sendLink`), kèm lời nhắn tuỳ chọn (link được nối vào cuối
    /// lời nhắn nếu lời nhắn chưa chứa link, như zca-js).
    pub async fn send_link(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        url: &str,
        text: Option<String>,
    ) -> Result<Message> {
        let url = normalize_url(url)
            .ok_or_else(|| Error::Data("link phải bắt đầu bằng http:// hoặc https://".into()))?;
        let zalo = self.zalo()?;
        let data = self.parsed_link(&url).await?.ok_or_else(|| {
            Error::Data("Zalo không đọc được link này để tạo thẻ xem trước".into())
        })?;
        let uid = zalo.own_id().to_owned();
        self.inner.limiter.acquire(thread_id).await;
        let client_ms = self.next_client_ms();
        let preview = mapping::link_preview_from_raw(&url, &data);
        let pending = pending_message(
            thread_id,
            kind,
            &uid,
            client_ms,
            Content::Link {
                url: url.clone(),
                title: preview.as_ref().and_then(|p| p.title.clone()),
                description: preview.as_ref().and_then(|p| p.description.clone()),
                thumb_url: preview.as_ref().and_then(|p| p.thumb_url.clone()),
            },
        );
        self.show_pending(&pending)?;
        let sent = zalo
            .send_link_with(
                &url,
                text.as_deref(),
                &data,
                0,
                thread_id,
                mapping::thread_type(kind),
                client_ms,
            )
            .await;
        self.finish_send(pending, sent.map_err(Into::into))
    }

    // ============================================================ lời mời vào nhóm

    /// Lời mời vào nhóm đang chờ (tối đa vài trang).
    pub async fn group_invites(&self) -> Result<Vec<GroupInvite>> {
        let zalo = self.zalo()?;
        let mut out: Vec<GroupInvite> = Vec::new();
        for page in 0..INVITE_PAGES {
            let list = zalo.get_group_invite_box_list(page).await?;
            for inv in list
                .invitations
                .iter()
                .filter_map(mapping::group_invite_from_raw)
            {
                if !out.iter().any(|x| x.group_id == inv.group_id) {
                    out.push(inv);
                }
            }
            if !list.has_more || list.invitations.is_empty() {
                break;
            }
        }
        Ok(out)
    }

    /// Đồng ý (`joinGroupInviteBox`) / từ chối (`deleteGroupInviteBox`, không chặn) lời mời.
    pub async fn respond_group_invite(&self, group_id: &str, accept: bool) -> Result<()> {
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(GROUP_ACTION_LIMIT_KEY).await;
        if accept {
            match zalo.join_group_invite_box(group_id).await {
                Ok(()) => {}
                Err(zproto::Error::Api {
                    code: ALREADY_MEMBER,
                    ..
                }) => {}
                Err(e) => return Err(e.into()),
            }
            if let Err(e) = self.refresh_group(&zalo, group_id).await {
                tracing::warn!("tải nhóm vừa vào lỗi: {e}");
            }
            self.emit(AppEvent::ContactsChanged);
            self.emit(AppEvent::ConversationsChanged);
        } else {
            zalo.delete_group_invite_box(&[group_id], false).await?;
        }
        Ok(())
    }

    /// Xem trước nhóm từ link mời.
    pub async fn group_link_info(&self, link: &str) -> Result<GroupLinkInfo> {
        let link = link.trim();
        if link.is_empty() {
            return Err(Error::Data("chưa nhập link nhóm".into()));
        }
        let zalo = self.zalo()?;
        let g = zalo.get_group_link_info(link).await?;
        let uid = zalo.own_id().to_owned();
        let known = self
            .with_store(|s| s.group(&g.group_id))?
            .is_some_and(|grp| grp.member_ids.contains(&uid));
        Ok(mapping::group_link_info_from_raw(&g, &uid, known))
    }

    /// Vào nhóm bằng link. `Ok(true)` = đã vào (hoặc đã ở trong nhóm), `Ok(false)` = nhóm cần
    /// duyệt, đã gửi yêu cầu.
    pub async fn join_group_link(&self, link: &str) -> Result<bool> {
        let link = link.trim();
        if link.is_empty() {
            return Err(Error::Data("chưa nhập link nhóm".into()));
        }
        let zalo = self.zalo()?;
        // Biết id nhóm để tải nhóm sau khi vào (chỉ đọc; lỗi thì vẫn thử vào).
        let group_id = match zalo.get_group_link_info(link).await {
            Ok(g) => Some(g.group_id).filter(|id| !id.is_empty()),
            Err(e) => {
                tracing::debug!("không xem trước được link nhóm: {e}");
                None
            }
        };
        self.inner.limiter.acquire(GROUP_ACTION_LIMIT_KEY).await;
        match zalo.join_group_link(link).await {
            Ok(()) => {}
            Err(zproto::Error::Api {
                code: ALREADY_MEMBER,
                ..
            }) => {}
            Err(zproto::Error::Api {
                code: JOIN_LINK_NEEDS_APPROVAL,
                ..
            }) => return Ok(false),
            Err(e) => return Err(e.into()),
        }
        if let Some(gid) = group_id
            && let Err(e) = self.refresh_group(&zalo, &gid).await
        {
            tracing::warn!("tải nhóm vừa vào lỗi: {e}");
        }
        self.emit(AppEvent::ContactsChanged);
        self.emit(AppEvent::ConversationsChanged);
        Ok(true)
    }

    // ============================================================ lời mời kết bạn

    /// Từ chối lời mời kết bạn của `user_id`.
    pub async fn reject_friend_request(&self, user_id: &str) -> Result<()> {
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(FRIEND_REQUEST_LIMIT_KEY).await;
        zalo.reject_friend_request(user_id).await?;
        self.with_store(|s| s.remove_friend_request(user_id))?;
        self.emit(AppEvent::ContactsChanged);
        Ok(())
    }

    /// Thu hồi lời mời kết bạn mình đã gửi cho `user_id`.
    pub async fn undo_friend_request(&self, user_id: &str) -> Result<()> {
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(FRIEND_REQUEST_LIMIT_KEY).await;
        zalo.undo_friend_request(user_id).await?;
        self.emit(AppEvent::ContactsChanged);
        Ok(())
    }

    /// Lời mời kết bạn mình đã gửi và đang chờ (`getSentFriendRequest`), mới nhất trước.
    pub async fn sent_friend_requests(&self) -> Result<Vec<User>> {
        let zalo = self.zalo()?;
        let sent = zalo.get_sent_friend_requests().await?;
        let mut items: Vec<(i64, User)> = sent
            .into_iter()
            .map(|(key, r)| {
                let id = if r.user_id.is_empty() { key } else { r.user_id };
                let known = self.user(&id).ok().flatten();
                let name = r
                    .display_name
                    .filter(|n| !n.trim().is_empty())
                    .or(r.zalo_name.filter(|n| !n.trim().is_empty()))
                    .or_else(|| known.as_ref().map(|u| u.display_name.clone()))
                    .unwrap_or_else(|| id.clone());
                let time = r.f_req_info.and_then(|i| i.time).unwrap_or(0);
                let user = User {
                    display_name: name,
                    avatar_url: r
                        .avatar
                        .filter(|a| !a.is_empty())
                        .or_else(|| known.as_ref().and_then(|u| u.avatar_url.clone())),
                    phone: known.as_ref().and_then(|u| u.phone.clone()),
                    is_friend: false,
                    id,
                };
                (time, user)
            })
            .collect();
        items.sort_by_key(|item| std::cmp::Reverse(item.0));
        Ok(items.into_iter().map(|(_, u)| u).collect())
    }

    // ============================================================ nhắc hẹn

    /// Nhắc hẹn của hội thoại: sắp tới trước, rồi các nhắc đã qua.
    pub async fn reminders(&self, thread_id: &str, kind: ThreadKind) -> Result<Vec<ReminderItem>> {
        let zalo = self.zalo()?;
        let raw = match zalo
            .get_list_reminder(thread_id, mapping::thread_type(kind), 1, REMINDER_COUNT)
            .await
        {
            Ok(r) => r,
            // Live: 1-1 chưa có nhắc hẹn nào trả -1 (chưa rõ nghĩa) → coi là danh sách rỗng.
            Err(zproto::Error::Api {
                code: REMINDER_LIST_EMPTY_CODE,
                ..
            }) if kind == ThreadKind::User => Vec::new(),
            Err(e) => return Err(e.into()),
        };
        let mut items: Vec<ReminderItem> = raw
            .iter()
            .filter_map(mapping::reminder_item_from_raw)
            .collect();
        mapping::sort_reminders(&mut items, now());
        Ok(items)
    }

    /// Tạo nhắc hẹn (1-1: `board/oneone/create`, nhóm: `board/topic/createv2`).
    pub async fn create_reminder(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        reminder: NewReminder,
    ) -> Result<()> {
        let title = reminder.title.trim();
        if title.is_empty() || title.chars().count() > MAX_TITLE_CHARS {
            return Err(Error::Data(format!(
                "tiêu đề nhắc hẹn phải có từ 1 tới {MAX_TITLE_CHARS} ký tự"
            )));
        }
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(CONV_ACTION_LIMIT_KEY).await;
        let opts = ReminderOptions {
            title: title.to_owned(),
            emoji: None,
            start_time: crate::store::ts_to_ms(reminder.at),
            repeat: mapping::reminder_repeat_to_raw(reminder.repeat),
        };
        zalo.create_reminder(&opts, thread_id, mapping::thread_type(kind))
            .await?;
        if kind == ThreadKind::Group {
            self.emit(AppEvent::GroupChanged {
                group_id: thread_id.to_owned(),
            });
        }
        Ok(())
    }

    /// Xoá nhắc hẹn.
    pub async fn remove_reminder(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        reminder_id: &str,
    ) -> Result<()> {
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(CONV_ACTION_LIMIT_KEY).await;
        zalo.remove_reminder(reminder_id, thread_id, mapping::thread_type(kind))
            .await?;
        if kind == ThreadKind::Group {
            self.emit(AppEvent::GroupChanged {
                group_id: thread_id.to_owned(),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 14/12/2026 lúc `h:m` giờ Việt Nam.
    fn vn(h: u8, m: u8) -> OffsetDateTime {
        let date = time::Date::from_calendar_date(2026, time::Month::December, 14).unwrap();
        let t = time::Time::from_hms(h, m, 0).unwrap();
        time::PrimitiveDateTime::new(date, t).assume_offset(UtcOffset::from_hms(7, 0, 0).unwrap())
    }

    #[test]
    fn until_8am() {
        assert_eq!(seconds_until_8am(vn(7, 0)), 3600);
        assert_eq!(seconds_until_8am(vn(8, 0)), 24 * 3600);
        assert_eq!(seconds_until_8am(vn(22, 30)), 9 * 3600 + 30 * 60);
    }

    #[test]
    fn urls_and_keywords() {
        assert_eq!(
            normalize_url(" https://www.rust-lang.org ").as_deref(),
            Some("https://www.rust-lang.org")
        );
        assert!(normalize_url("ftp://x").is_none());
        assert!(normalize_url("https://").is_none());
        assert!(normalize_url("https://a b").is_none());
        assert_eq!(normalize_keyword(" /chao "), "chao");
    }
}
