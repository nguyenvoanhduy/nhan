//! Phase 6.5 (2, 6): bình chọn, bảng tin nhóm, ghi chú, thẻ phân loại hội thoại.

use shared::model::{BoardItem, GroupRole, Label, NewPoll, PollDetail, ThreadId, ThreadKind};
use zproto::types::board::{CreatePollOptions, LabelData, label_conv};

use super::{Core, GROUP_ACTION_LIMIT_KEY, PROFILE_ACTION_LIMIT_KEY, clean_ids, lock, now, now_ms};
use crate::bus::AppEvent;
use crate::mapping;
use crate::store::StoredLabels;
use crate::{Error, Result};

/// Số mục bảng tin lấy mỗi lần (một trang).
const BOARD_PAGE_SIZE: u32 = 50;
/// Giới hạn phương án của một bình chọn.
const MAX_POLL_OPTIONS: usize = 30;
const MAX_POLL_TEXT_CHARS: usize = 200;
const MAX_NOTE_CHARS: usize = 1000;

fn poll_i64(poll_id: u64) -> Result<i64> {
    i64::try_from(poll_id)
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| Error::Data("mã bình chọn không hợp lệ".into()))
}

/// Kiểm tra / làm sạch phương án thêm vào `current` (xem [`Core::add_poll_options`]).
fn new_poll_options(current: &PollDetail, options: &[String]) -> Result<Vec<String>> {
    let mut seen: Vec<String> = current
        .options
        .iter()
        .map(|o| o.text.trim().to_lowercase())
        .collect();
    let mut out = Vec::new();
    for o in options {
        let t = o.trim();
        if t.is_empty() {
            continue;
        }
        if t.chars().count() > MAX_POLL_TEXT_CHARS {
            return Err(Error::Data(format!(
                "phương án tối đa {MAX_POLL_TEXT_CHARS} ký tự"
            )));
        }
        let key = t.to_lowercase();
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        out.push(t.to_owned());
    }
    if out.is_empty() {
        return Err(Error::Data(
            "hãy nhập phương án mới (khác các phương án đã có)".into(),
        ));
    }
    if current.options.len() + out.len() > MAX_POLL_OPTIONS {
        return Err(Error::Data(format!(
            "bình chọn tối đa {MAX_POLL_OPTIONS} phương án"
        )));
    }
    Ok(out)
}

/// Gắn / bỏ thẻ cho hội thoại trên danh sách thẻ thô: bỏ `thread_id` khỏi mọi thẻ, rồi thêm vào
/// thẻ `label_id` (nếu có). `user_prefix`: tiền tố của id 1-1 (`""` hoặc `"u"`, theo dữ liệu
/// sẵn có). Trả `Ok(false)` nếu không có gì đổi; lỗi nếu không có thẻ `label_id`.
pub(crate) fn assign_label(
    labels: &mut [LabelData],
    thread_id: &str,
    is_group: bool,
    label_id: Option<i64>,
    user_prefix: &str,
) -> Result<bool> {
    if let Some(id) = label_id
        && !labels.iter().any(|l| l.id == id)
    {
        return Err(Error::Data("không tìm thấy thẻ phân loại này".into()));
    }
    let entry = if is_group {
        label_conv::format(thread_id, true)
    } else {
        format!("{user_prefix}{thread_id}")
    };
    let mut changed = false;
    for l in labels.iter_mut() {
        let wanted = Some(l.id) == label_id;
        let before = l.conversations.len();
        let mut has = false;
        l.conversations.retain(|c| {
            let (id, g) = label_conv::parse(c);
            let same = id == thread_id && g == is_group;
            if same && wanted && !has {
                has = true;
                return true; // giữ nguyên dạng cũ
            }
            !same
        });
        if l.conversations.len() != before {
            changed = true;
        }
        if wanted && !has {
            l.conversations.push(entry.clone());
            changed = true;
        }
    }
    Ok(changed)
}

/// Tiền tố id 1-1 đang dùng trong dữ liệu thẻ: `"u"` nếu có mục `u<id>`, không thì `""`
/// (**đoán** — tài khoản thử chưa có hội thoại nào được gắn thẻ, xem protocol-notes 6.7).
fn user_prefix(labels: &[LabelData]) -> &'static str {
    let uses_u = labels
        .iter()
        .flat_map(|l| &l.conversations)
        .any(|c| c.starts_with('u'));
    if uses_u { "u" } else { "" }
}

impl Core {
    pub(super) fn remember_poll_group(&self, poll_id: u64, group_id: &str) {
        if !group_id.is_empty() {
            lock(&self.inner.poll_groups).insert(poll_id, group_id.to_owned());
        }
    }

    /// Nhóm của bình chọn (bộ nhớ, rồi tin đã lưu); rỗng nếu chưa biết.
    fn poll_group(&self, poll_id: u64) -> ThreadId {
        if let Some(g) = lock(&self.inner.poll_groups).get(&poll_id) {
            return g.clone();
        }
        self.with_store(|s| s.poll_group(poll_id))
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    /// Chi tiết bình chọn (luôn hỏi máy chủ).
    pub async fn poll(&self, poll_id: u64) -> Result<PollDetail> {
        let id = poll_i64(poll_id)?;
        let zalo = self.zalo()?;
        let raw = zalo.get_poll_detail(id).await?;
        let uid = zalo.own_id().to_owned();
        let d = mapping::poll_detail(&raw, &self.poll_group(poll_id), &uid, now_ms());
        self.remember_poll_group(poll_id, &d.group_id);
        Ok(d)
    }

    /// Bỏ phiếu: `option_ids` là toàn bộ lựa chọn của mình sau khi bấm (rỗng = rút phiếu).
    pub async fn vote_poll(&self, poll_id: u64, option_ids: &[u64]) -> Result<PollDetail> {
        let id = poll_i64(poll_id)?;
        let current = self.poll(poll_id).await?;
        if current.closed {
            return Err(Error::Data("bình chọn đã khoá".into()));
        }
        let mut ids: Vec<u64> = option_ids.to_vec();
        ids.sort_unstable();
        ids.dedup();
        if !current.multi_choice && ids.len() > 1 {
            return Err(Error::Data(
                "bình chọn này chỉ cho chọn một phương án".into(),
            ));
        }
        if ids
            .iter()
            .any(|o| !current.options.iter().any(|x| x.id == *o))
        {
            return Err(Error::Data("phương án không còn trong bình chọn".into()));
        }
        let ids: Vec<i64> = ids
            .into_iter()
            .filter_map(|o| i64::try_from(o).ok())
            .collect();
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(GROUP_ACTION_LIMIT_KEY).await;
        zalo.vote_poll(id, &ids).await?;
        // Đọc lại để có số phiếu / người bỏ phiếu mới nhất.
        let fresh = self.poll(poll_id).await?;
        self.emit(AppEvent::PollChanged { poll_id });
        Ok(fresh)
    }

    /// Tạo bình chọn trong nhóm; trả id. Nhóm khoá tạo bình chọn → chỉ trưởng/phó.
    pub async fn create_poll(&self, group_id: &str, poll: &NewPoll) -> Result<u64> {
        let question = poll.question.trim();
        if question.is_empty() {
            return Err(Error::Data("hãy nhập câu hỏi".into()));
        }
        let options = clean_ids(&poll.options, None);
        if options.len() < 2 {
            return Err(Error::Data(
                "bình chọn cần ít nhất 2 phương án khác nhau".into(),
            ));
        }
        if options.len() > MAX_POLL_OPTIONS {
            return Err(Error::Data(format!(
                "bình chọn tối đa {MAX_POLL_OPTIONS} phương án"
            )));
        }
        if std::iter::once(question)
            .chain(options.iter().map(String::as_str))
            .any(|t| t.chars().count() > MAX_POLL_TEXT_CHARS)
        {
            return Err(Error::Data(format!(
                "câu hỏi / phương án tối đa {MAX_POLL_TEXT_CHARS} ký tự"
            )));
        }
        let expired_time = match poll.expires_at {
            Some(t) if t <= now() => {
                return Err(Error::Data("thời hạn bình chọn phải ở tương lai".into()));
            }
            Some(t) => (t.unix_timestamp_nanos() / 1_000_000) as i64,
            None => 0,
        };
        let (g, role) = self.my_group_role(group_id)?;
        if role == GroupRole::Member && g.settings.is_some_and(|s| s.lock_create_poll) {
            return Err(Error::Data(
                "nhóm chỉ cho trưởng hoặc phó nhóm tạo bình chọn".into(),
            ));
        }
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(GROUP_ACTION_LIMIT_KEY).await;
        let created = zalo
            .create_poll(
                group_id,
                &CreatePollOptions {
                    question: question.to_owned(),
                    options,
                    expired_time,
                    allow_multi_choices: poll.multi_choice,
                    allow_add_new_option: poll.allow_add_option,
                    hide_vote_preview: false,
                    is_anonymous: poll.anonymous,
                },
            )
            .await?;
        let id = u64::try_from(created.poll_id)
            .ok()
            .filter(|id| *id > 0)
            .ok_or_else(|| Error::Data("Zalo không trả về mã bình chọn".into()))?;
        self.remember_poll_group(id, group_id);
        self.emit(AppEvent::PollChanged { poll_id: id });
        self.emit(AppEvent::GroupChanged {
            group_id: group_id.to_owned(),
        });
        Ok(id)
    }

    /// Thêm phương án vào bình chọn (Phase 6.6). Cho phép khi bình chọn chưa khoá và (cho thành
    /// viên thêm phương án, hoặc mình là người tạo). Phương án: bỏ khoảng trắng, bỏ trùng (kể cả
    /// trùng phương án sẵn có, không phân biệt hoa thường), ≤ 200 ký tự, tổng ≤ 30. Phiếu đang
    /// chọn của mình được giữ nguyên. Trả chi tiết mới và báo `PollChanged`.
    pub async fn add_poll_options(&self, poll_id: u64, options: &[String]) -> Result<PollDetail> {
        let id = poll_i64(poll_id)?;
        let current = self.poll(poll_id).await?;
        if current.closed {
            return Err(Error::Data("bình chọn đã khoá".into()));
        }
        let uid = self.own_id().ok_or(Error::NotLoggedIn)?;
        let is_creator = current.creator_id.as_deref() == Some(uid.as_str());
        if !current.allow_add_option && !is_creator {
            return Err(Error::Data(
                "bình chọn này không cho thành viên thêm phương án".into(),
            ));
        }
        let new = new_poll_options(&current, options)?;
        let voted: Vec<i64> = current
            .options
            .iter()
            .filter(|o| o.voted)
            .filter_map(|o| i64::try_from(o.id).ok())
            .collect();
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(GROUP_ACTION_LIMIT_KEY).await;
        zalo.add_poll_options(id, &new, &voted).await?;
        let fresh = self.poll(poll_id).await?;
        self.emit(AppEvent::PollChanged { poll_id });
        Ok(fresh)
    }

    /// Khoá bình chọn (người tạo, hoặc trưởng/phó nhóm).
    pub async fn lock_poll(&self, poll_id: u64) -> Result<()> {
        let id = poll_i64(poll_id)?;
        let d = self.poll(poll_id).await?;
        if d.closed {
            return Ok(());
        }
        let uid = self.own_id().ok_or(Error::NotLoggedIn)?;
        let is_creator = d.creator_id.as_deref() == Some(uid.as_str());
        let is_admin = !d.group_id.is_empty()
            && matches!(
                self.my_group_role(&d.group_id).map(|(_, r)| r),
                Ok(GroupRole::Owner | GroupRole::Deputy)
            );
        if !is_creator && !is_admin {
            return Err(Error::Data(
                "chỉ người tạo hoặc trưởng/phó nhóm mới khoá được bình chọn".into(),
            ));
        }
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(GROUP_ACTION_LIMIT_KEY).await;
        zalo.lock_poll(id).await?;
        self.emit(AppEvent::PollChanged { poll_id });
        Ok(())
    }

    /// Bảng tin nhóm (tin ghim, ghi chú, bình chọn), mới nhất trước.
    pub async fn group_board(&self, group_id: &str) -> Result<Vec<BoardItem>> {
        let zalo = self.zalo()?;
        let b = zalo.get_list_board(group_id, 1, BOARD_PAGE_SIZE).await?;
        let mut items: Vec<(BoardItem, i64)> = b
            .items
            .iter()
            .filter_map(|it| mapping::board_item(&it.entry()))
            .collect();
        for (it, _) in &items {
            if let BoardItem::Poll { poll_id, .. } = it {
                self.remember_poll_group(*poll_id, group_id);
            }
        }
        items.sort_by_key(|(_, t)| std::cmp::Reverse(*t));
        Ok(items.into_iter().map(|(it, _)| it).collect())
    }

    /// Tạo ghi chú nhóm (`pin` = ghim lên đầu hội thoại). Tôn trọng cài đặt khoá tạo ghi chú /
    /// chỉ trưởng-phó được ghim.
    pub async fn create_note(&self, group_id: &str, title: &str, pin: bool) -> Result<()> {
        let title = title.trim();
        if title.is_empty() {
            return Err(Error::Data("ghi chú không được để trống".into()));
        }
        if title.chars().count() > MAX_NOTE_CHARS {
            return Err(Error::Data(format!(
                "ghi chú tối đa {MAX_NOTE_CHARS} ký tự"
            )));
        }
        let (g, role) = self.my_group_role(group_id)?;
        if role == GroupRole::Member {
            let st = g.settings.unwrap_or_default();
            if st.lock_create_note {
                return Err(Error::Data(
                    "nhóm chỉ cho trưởng hoặc phó nhóm tạo ghi chú".into(),
                ));
            }
            if pin && st.admin_only_pin {
                return Err(Error::Data(
                    "nhóm chỉ cho trưởng hoặc phó nhóm ghim ghi chú".into(),
                ));
            }
        }
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(GROUP_ACTION_LIMIT_KEY).await;
        zalo.create_note(group_id, title, pin).await?;
        self.emit(AppEvent::GroupChanged {
            group_id: group_id.to_owned(),
        });
        Ok(())
    }

    /// Thẻ phân loại đã đồng bộ (cục bộ).
    pub fn labels(&self) -> Result<Vec<Label>> {
        Ok(self.with_store(|s| s.labels())?.labels)
    }

    /// Tải lại thẻ phân loại (`getLabels`) vào Store, báo `LabelsChanged`.
    pub async fn refresh_labels(&self) -> Result<()> {
        let zalo = self.zalo()?;
        let raw = zalo.get_labels().await?;
        let stored = StoredLabels {
            version: raw.version,
            labels: mapping::labels_from_raw(&raw),
        };
        self.with_store(|s| s.save_labels(&stored))?;
        self.emit(AppEvent::LabelsChanged);
        Ok(())
    }

    /// Gắn hội thoại vào thẻ `label_id` (`None` = bỏ khỏi mọi thẻ). Một hội thoại ≤ 1 thẻ.
    /// Lấy danh sách + phiên bản mới nhất từ Zalo rồi ghi lại toàn bộ (`updateLabels` đòi đúng
    /// phiên bản hiện tại).
    pub async fn set_conversation_label(
        &self,
        thread_id: &str,
        label_id: Option<i64>,
    ) -> Result<()> {
        let thread_id = thread_id.trim();
        if thread_id.is_empty() {
            return Err(Error::Data("thiếu hội thoại".into()));
        }
        let is_group = match self.with_store(|s| s.thread_meta(thread_id))? {
            Some(m) => m.kind == ThreadKind::Group,
            None => self.with_store(|s| s.group(thread_id))?.is_some(),
        };
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(PROFILE_ACTION_LIMIT_KEY).await;
        let fresh = zalo.get_labels().await?;
        let mut data = fresh.label_data.clone();
        let prefix = user_prefix(&data);
        let stored = if assign_label(&mut data, thread_id, is_group, label_id, prefix)? {
            let updated = zalo.update_labels(&data, fresh.version).await?;
            // Response rỗng bất thường → giữ bản mình vừa gửi.
            let labels = if updated.label_data.is_empty() && !data.is_empty() {
                mapping::labels_from_raw(&zproto::types::board::Labels {
                    label_data: data,
                    ..updated.clone()
                })
            } else {
                mapping::labels_from_raw(&updated)
            };
            StoredLabels {
                version: updated.version.max(fresh.version),
                labels,
            }
        } else {
            StoredLabels {
                version: fresh.version,
                labels: mapping::labels_from_raw(&fresh),
            }
        };
        self.with_store(|s| s.save_labels(&stored))?;
        self.emit(AppEvent::LabelsChanged);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::model::PollOption;

    fn poll_with(texts: &[&str]) -> PollDetail {
        PollDetail {
            id: 1,
            group_id: "5".into(),
            question: "Q".into(),
            options: texts
                .iter()
                .enumerate()
                .map(|(i, t)| PollOption {
                    id: i as u64 + 1,
                    text: (*t).into(),
                    votes: 0,
                    voted: false,
                    voter_ids: Vec::new(),
                })
                .collect(),
            creator_id: Some("1".into()),
            multi_choice: false,
            allow_add_option: true,
            anonymous: false,
            closed: false,
            expires_at: None,
            total_voters: 0,
        }
    }

    #[test]
    fn new_poll_options_rules() {
        let p = poll_with(&["Đà Lạt", "Huế"]);
        let s = |v: &[&str]| v.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
        // Bỏ trống, bỏ trùng (kể cả với phương án sẵn có, không phân biệt hoa thường).
        assert_eq!(
            new_poll_options(&p, &s(&["  Hội An ", "", "huế", "hội an", "Sa Pa"])).unwrap(),
            ["Hội An", "Sa Pa"]
        );
        assert!(new_poll_options(&p, &s(&["  ", "ĐÀ LẠT"])).is_err());
        assert!(new_poll_options(&p, &["x".repeat(201)]).is_err());
        assert!(new_poll_options(&p, &["ầ".repeat(200)]).is_ok());
        let many: Vec<String> = (0..28).map(|i| format!("P{i}")).collect();
        assert_eq!(new_poll_options(&p, &many).unwrap().len(), 28);
        let too_many: Vec<String> = (0..29).map(|i| format!("P{i}")).collect();
        assert!(new_poll_options(&p, &too_many).is_err());
    }

    fn label(id: i64, convs: &[&str]) -> LabelData {
        LabelData {
            id,
            text: format!("T{id}"),
            conversations: convs.iter().map(|c| (*c).to_owned()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn assign_moves_thread_between_labels() {
        let mut ls = vec![label(1, &["100", "g5"]), label(2, &[])];
        assert!(assign_label(&mut ls, "100", false, Some(2), "").unwrap());
        assert_eq!(ls[0].conversations, ["g5"]);
        assert_eq!(ls[1].conversations, ["100"]);
        // Đã đúng → không đổi.
        assert!(!assign_label(&mut ls, "100", false, Some(2), "").unwrap());
        // Nhóm cùng số id với người dùng không bị đụng.
        assert!(assign_label(&mut ls, "5", false, Some(1), "").unwrap());
        assert_eq!(ls[0].conversations, ["g5", "5"]);
        // Bỏ khỏi mọi thẻ.
        assert!(assign_label(&mut ls, "5", true, None, "").unwrap());
        assert_eq!(ls[0].conversations, ["5"]);
        // Thẻ không tồn tại.
        assert!(assign_label(&mut ls, "5", true, Some(9), "").is_err());
    }

    #[test]
    fn assign_follows_user_prefix_and_dedups() {
        let mut ls = vec![label(1, &["u7", "u7"]), label(2, &["u8"])];
        assert_eq!(user_prefix(&ls), "u");
        assert!(assign_label(&mut ls, "7", false, Some(1), "u").unwrap());
        assert_eq!(ls[0].conversations, ["u7"]);
        assert!(assign_label(&mut ls, "9", false, Some(2), "u").unwrap());
        assert_eq!(ls[1].conversations, ["u8", "u9"]);
        assert_eq!(user_prefix(&[label(1, &["g1", "2"])]), "");
    }
}
