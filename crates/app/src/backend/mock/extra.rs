//! MockBackend — Phase 6.5: media trên máy, bình chọn, trang cá nhân, quản trị nhóm, bảng tin,
//! thẻ phân loại. Quyền được kiểm tra giống Zalo (trưởng nhóm / phó nhóm / thành viên) để giao
//! diện thấy lỗi nếu lỡ cho bấm thao tác không được phép.

use std::rc::Rc;

use dioxus::core::spawn_forever;
use dioxus::prelude::document;
use shared::model::{
    BoardItem, Content, Gender, GroupRole, GroupSettings, Label, NewPoll, OutgoingFile, PollDetail,
    PollOption, ThreadKind, User, UserProfile,
};
use time::Duration;

use super::data::{self, ME};
use super::{AppEvent, BResult, Inner};
use crate::util::{data_url, now, sleep};

/// Ảnh đại diện tối đa (giống giới hạn của Zalo cho ảnh đại diện).
const MAX_AVATAR_BYTES: usize = 10 * 1024 * 1024;
const MAX_ALIAS_CHARS: usize = 50;
const MAX_NAME_CHARS: usize = 50;
const MAX_POLL_OPTIONS: usize = 10;

fn err<T>(msg: &str) -> BResult<T> {
    Err(msg.to_string())
}

/// Ảnh JPEG/PNG dùng làm ảnh đại diện → `data:` URL.
fn avatar_url(image: &OutgoingFile) -> BResult<String> {
    let mime = image
        .mime
        .clone()
        .or_else(|| crate::util::guess_mime(&image.name).map(str::to_string))
        .unwrap_or_default();
    if !matches!(mime.as_str(), "image/jpeg" | "image/png") {
        return err("Chỉ dùng được ảnh JPEG hoặc PNG");
    }
    if image.bytes.len() > MAX_AVATAR_BYTES {
        return err("Ảnh lớn hơn 10 MB");
    }
    Ok(data_url(&mime, &image.bytes))
}

/// "Ngày sinh" dạng YYYY-MM-DD hợp lệ?
fn valid_dob(s: &str) -> bool {
    let p: Vec<&str> = s.split('-').collect();
    p.len() == 3
        && p[0].len() == 4
        && p.iter().all(|x| x.chars().all(|c| c.is_ascii_digit()))
        && p[1].parse::<u8>().is_ok_and(|m| (1..=12).contains(&m))
        && p[2].parse::<u8>().is_ok_and(|d| (1..=31).contains(&d))
}

impl Inner {
    // ------------------------------------------------------------ tên, hồ sơ

    /// Tên hiển thị: tên gợi nhớ nếu có, không thì tên gốc.
    fn display_name(&self, id: &str) -> Option<String> {
        let alias = self.extras.borrow().get(id).and_then(|e| e.alias.clone());
        alias.or_else(|| data::name_of(id))
    }

    /// Đổi tên hiển thị của `id` ở mọi nơi (danh bạ, tiêu đề hội thoại, tên người gửi).
    pub(super) fn apply_alias(&self, id: &str) {
        let Some(name) = self.display_name(id) else {
            return;
        };
        for u in self
            .users
            .borrow_mut()
            .iter_mut()
            .chain(self.others.borrow_mut().iter_mut())
        {
            if u.id == id {
                u.display_name = name.clone();
            }
        }
        for t in self.threads.borrow_mut().iter_mut() {
            if t.conv.id == id {
                t.conv.title = name.clone();
            }
            for m in t.msgs.iter_mut().filter(|m| m.sender_id == id) {
                m.sender_name = Some(name.clone());
            }
        }
    }

    fn mutual_groups(&self, id: &str) -> Vec<String> {
        self.groups
            .borrow()
            .iter()
            .filter(|g| {
                g.member_ids.iter().any(|m| m == id) && g.member_ids.iter().any(|m| m == ME)
            })
            .map(|g| g.id.clone())
            .collect()
    }

    fn profile(&self, id: &str) -> BResult<UserProfile> {
        let mut user = if id == ME {
            self.me.borrow().clone()
        } else {
            self.user(id)
                .ok_or_else(|| "Không tìm thấy người dùng này".to_string())?
        };
        if id != ME {
            // Tên gốc; tên gợi nhớ nằm riêng ở `alias`.
            if let Some(n) = data::name_of(id) {
                user.display_name = n;
            }
            user.is_friend = self.is_friend(id);
        }
        let extra = self.extras.borrow().get(id).cloned().unwrap_or_default();
        Ok(UserProfile {
            alias: extra.alias,
            gender: extra.gender,
            dob: extra.dob,
            bio: extra.bio,
            cover_url: extra.cover.map(|c| data::photo(c, 680, 220)),
            last_online: extra
                .last_online_mins
                .filter(|_| id != ME)
                .map(|m| now() - Duration::minutes(m)),
            is_blocked: extra.blocked,
            request_sent: self.sent_requests.borrow().iter().any(|s| s == id),
            mutual_group_ids: if id == ME {
                Vec::new()
            } else {
                self.mutual_groups(id)
            },
            user,
        })
    }

    pub(super) async fn user_profile(self: Rc<Self>, id: String) -> BResult<UserProfile> {
        sleep(300).await;
        self.profile(&id)
    }

    pub(super) async fn remove_friend(self: Rc<Self>, id: String) -> BResult<()> {
        sleep(400).await;
        let removed = {
            let mut users = self.users.borrow_mut();
            let i = users
                .iter()
                .position(|u| u.id == id)
                .ok_or_else(|| "Hai bạn chưa là bạn bè".to_string())?;
            users.remove(i)
        };
        self.others.borrow_mut().push(User {
            is_friend: false,
            ..removed
        });
        self.contacts_changed();
        Ok(())
    }

    pub(super) async fn set_blocked(self: Rc<Self>, id: String, blocked: bool) -> BResult<()> {
        if id == ME {
            return err("Không thể tự chặn chính mình");
        }
        sleep(300).await;
        self.extras.borrow_mut().entry(id).or_default().blocked = blocked;
        self.emit(AppEvent::ContactsChanged);
        Ok(())
    }

    pub(super) async fn set_alias(
        self: Rc<Self>,
        id: String,
        alias: Option<String>,
    ) -> BResult<()> {
        let alias = alias
            .map(|a| a.trim().to_string())
            .filter(|a| !a.is_empty());
        if alias
            .as_ref()
            .is_some_and(|a| a.chars().count() > MAX_ALIAS_CHARS)
        {
            return Err(format!("Tên gợi nhớ tối đa {MAX_ALIAS_CHARS} ký tự"));
        }
        sleep(300).await;
        self.extras
            .borrow_mut()
            .entry(id.clone())
            .or_default()
            .alias = alias;
        self.apply_alias(&id);
        self.contacts_changed();
        Ok(())
    }

    pub(super) async fn update_my_profile(
        self: Rc<Self>,
        name: String,
        dob: Option<String>,
        gender: Gender,
        bio: Option<String>,
    ) -> BResult<()> {
        let name = name.trim().to_string();
        if name.is_empty() {
            return err("Tên hiển thị không được để trống");
        }
        if name.chars().count() > MAX_NAME_CHARS {
            return Err(format!("Tên hiển thị tối đa {MAX_NAME_CHARS} ký tự"));
        }
        let dob = dob.filter(|d| !d.trim().is_empty());
        if dob.as_deref().is_some_and(|d| !valid_dob(d)) {
            return err("Ngày sinh không hợp lệ");
        }
        sleep(500).await;
        self.me.borrow_mut().display_name = name;
        let mut extras = self.extras.borrow_mut();
        let e = extras.entry(ME.into()).or_default();
        e.dob = dob;
        e.gender = gender;
        e.bio = bio.map(|b| b.trim().to_string()).filter(|b| !b.is_empty());
        drop(extras);
        self.contacts_changed();
        Ok(())
    }

    pub(super) async fn change_my_avatar(self: Rc<Self>, image: OutgoingFile) -> BResult<()> {
        let url = avatar_url(&image)?;
        sleep(600).await;
        self.me.borrow_mut().avatar_url = Some(url);
        self.contacts_changed();
        Ok(())
    }

    // ------------------------------------------------------------ media

    /// Lần đầu gặp một URL: giả lập "đã tải về cache" sau một nhịp → `MediaCached`.
    pub(super) fn media_src(self: &Rc<Self>, url: &str) -> String {
        let first = self.cached_media.borrow_mut().insert(url.to_string());
        if first && !url.is_empty() {
            let (inner, url) = (self.clone(), url.to_string());
            spawn_forever(async move {
                sleep(400).await;
                inner.emit(AppEvent::MediaCached { url });
            });
        }
        url.to_string()
    }

    pub(super) async fn save_media(self: Rc<Self>, url: String, name: String) -> BResult<String> {
        if url.is_empty() {
            return err("Tệp chưa tải lên xong");
        }
        sleep(500).await;
        let name = if name.trim().is_empty() {
            "tep-nhan".to_string()
        } else {
            name.replace(['/', '\\'], "_")
        };
        // Trùng tên → "ten (1).ext", "ten (2).ext"...
        let mut saved = self.saved_names.borrow_mut();
        let (stem, ext) = match name.rsplit_once('.') {
            Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
            _ => (name.clone(), String::new()),
        };
        let mut file = name.clone();
        let mut n = 1;
        while saved.contains(&file) {
            file = format!("{stem} ({n}){ext}");
            n += 1;
        }
        saved.push(file.clone());
        Ok(format!("C:\\Users\\Nam\\Downloads\\{file}"))
    }

    pub(super) fn reveal_path(&self, path: &str) -> BResult<()> {
        // Ghi lại cho e2e kiểm tra.
        let _ = document::eval(&format!(
            "window.__nhanRevealed = {};",
            crate::util::js_str(path)
        ));
        Ok(())
    }

    // ------------------------------------------------------------ bình chọn

    /// Bản gửi cho giao diện: bình chọn ẩn danh không lộ người chọn.
    pub(super) fn poll_view(&self, id: u64) -> BResult<PollDetail> {
        let mut p = self
            .polls
            .borrow()
            .iter()
            .find(|p| p.id == id)
            .cloned()
            .ok_or_else(|| "Bình chọn không còn tồn tại".to_string())?;
        if p.anonymous {
            for o in &mut p.options {
                o.voter_ids.clear();
            }
        }
        Ok(p)
    }

    pub(super) async fn poll(self: Rc<Self>, id: u64) -> BResult<PollDetail> {
        sleep(250).await;
        self.poll_view(id)
    }

    pub(super) async fn vote_poll(
        self: Rc<Self>,
        id: u64,
        picked: Vec<u64>,
    ) -> BResult<PollDetail> {
        sleep(300).await;
        {
            let mut polls = self.polls.borrow_mut();
            let p = polls
                .iter_mut()
                .find(|p| p.id == id)
                .ok_or_else(|| "Bình chọn không còn tồn tại".to_string())?;
            if p.closed || p.expires_at.is_some_and(|t| t < now()) {
                return err("Bình chọn đã khoá");
            }
            if !p.multi_choice && picked.len() > 1 {
                return err("Bình chọn này chỉ được chọn một phương án");
            }
            if picked.iter().any(|o| !p.options.iter().any(|x| x.id == *o)) {
                return err("Phương án không còn tồn tại");
            }
            for o in &mut p.options {
                let on = picked.contains(&o.id);
                o.voter_ids.retain(|v| v != ME);
                if on {
                    o.voter_ids.push(ME.into());
                }
                o.voted = on;
                o.votes = o.voter_ids.len() as u32;
            }
            p.total_voters = data::total_voters(p);
        }
        self.emit(AppEvent::PollChanged { poll_id: id });
        self.poll_view(id)
    }

    pub(super) async fn create_poll(
        self: Rc<Self>,
        group_id: String,
        poll: NewPoll,
    ) -> BResult<u64> {
        let question = poll.question.trim().to_string();
        let options: Vec<String> = poll
            .options
            .iter()
            .map(|o| o.trim().to_string())
            .filter(|o| !o.is_empty())
            .collect();
        if question.is_empty() {
            return err("Hãy nhập câu hỏi bình chọn");
        }
        if options.len() < 2 || options.len() > MAX_POLL_OPTIONS {
            return Err(format!("Cần từ 2 tới {MAX_POLL_OPTIONS} phương án"));
        }
        if poll.expires_at.is_some_and(|t| t <= now()) {
            return err("Thời hạn phải ở tương lai");
        }
        let (role, s) = self.perms(&group_id)?;
        if role == GroupRole::Member && s.lock_create_poll {
            return err("Chỉ trưởng/phó nhóm được tạo bình chọn trong nhóm này");
        }
        sleep(500).await;
        let id = 600 + self.next();
        let detail = PollDetail {
            id,
            group_id: group_id.clone(),
            question: question.clone(),
            options: options
                .into_iter()
                .enumerate()
                .map(|(i, text)| PollOption {
                    id: i as u64 + 1,
                    text,
                    votes: 0,
                    voted: false,
                    voter_ids: Vec::new(),
                })
                .collect(),
            creator_id: Some(ME.into()),
            multi_choice: poll.multi_choice,
            allow_add_option: poll.allow_add_option,
            anonymous: poll.anonymous,
            closed: false,
            expires_at: poll.expires_at,
            total_voters: 0,
        };
        self.polls.borrow_mut().push(detail);
        self.boards
            .borrow_mut()
            .entry(group_id.clone())
            .or_default()
            .insert(
                0,
                BoardItem::Poll {
                    poll_id: id,
                    question: question.clone(),
                },
            );
        let pending = self.push_pending(
            &group_id,
            ThreadKind::Group,
            Content::Poll {
                poll_id: id,
                question,
            },
            None,
            Vec::new(),
        );
        self.confirm(&pending)?;
        self.emit(AppEvent::ConversationsChanged);
        self.emit(AppEvent::GroupChanged { group_id });
        Ok(id)
    }

    pub(super) async fn lock_poll(self: Rc<Self>, id: u64) -> BResult<()> {
        let (gid, creator) = {
            let polls = self.polls.borrow();
            let p = polls
                .iter()
                .find(|p| p.id == id)
                .ok_or_else(|| "Bình chọn không còn tồn tại".to_string())?;
            (p.group_id.clone(), p.creator_id.clone())
        };
        let (role, _) = self.perms(&gid)?;
        if creator.as_deref() != Some(ME) && role == GroupRole::Member {
            return err("Chỉ người tạo hoặc trưởng/phó nhóm được khoá bình chọn");
        }
        sleep(300).await;
        if let Some(p) = self.polls.borrow_mut().iter_mut().find(|p| p.id == id) {
            p.closed = true;
        }
        self.emit(AppEvent::PollChanged { poll_id: id });
        Ok(())
    }

    // ------------------------------------------------------------ quản trị nhóm

    /// Vai trò của mình + cài đặt (mặc định nếu chưa biết) trong nhóm.
    pub(super) fn perms(&self, group_id: &str) -> BResult<(GroupRole, GroupSettings)> {
        let groups = self.groups.borrow();
        let g = groups
            .iter()
            .find(|g| g.id == group_id)
            .ok_or_else(|| "Bạn không còn ở trong nhóm này".to_string())?;
        Ok((g.role_of(ME), g.settings.unwrap_or_default()))
    }

    fn admin_only(&self, group_id: &str) -> BResult<GroupRole> {
        let (role, _) = self.perms(group_id)?;
        if role == GroupRole::Member {
            return err("Chỉ trưởng/phó nhóm làm được việc này");
        }
        Ok(role)
    }

    fn owner_only(&self, group_id: &str) -> BResult<()> {
        let (role, _) = self.perms(group_id)?;
        if role != GroupRole::Owner {
            return err("Chỉ trưởng nhóm làm được việc này");
        }
        Ok(())
    }

    fn group_changed(&self, group_id: &str) {
        self.emit(AppEvent::GroupChanged {
            group_id: group_id.to_string(),
        });
        self.contacts_changed();
    }

    pub(super) async fn set_group_deputy(
        self: Rc<Self>,
        gid: String,
        uid: String,
        deputy: bool,
    ) -> BResult<()> {
        self.owner_only(&gid)?;
        if uid == ME {
            return err("Không thể đổi vai trò của chính mình");
        }
        sleep(350).await;
        self.with_group(&gid, |g| {
            if !g.member_ids.contains(&uid) {
                return err("Người này không còn trong nhóm");
            }
            g.admin_ids.retain(|a| *a != uid);
            if deputy {
                g.admin_ids.push(uid.clone());
            }
            Ok(())
        })?;
        let name = self.names(std::slice::from_ref(&uid));
        let text = if deputy {
            format!("Bạn đã bổ nhiệm {name} làm phó nhóm")
        } else {
            format!("Bạn đã bỏ quyền phó nhóm của {name}")
        };
        self.system_msg(&gid, ThreadKind::Group, text);
        self.group_changed(&gid);
        Ok(())
    }

    pub(super) async fn transfer_group_owner(
        self: Rc<Self>,
        gid: String,
        uid: String,
    ) -> BResult<()> {
        self.owner_only(&gid)?;
        if uid == ME {
            return err("Bạn đang là trưởng nhóm");
        }
        sleep(500).await;
        self.with_group(&gid, |g| {
            if !g.member_ids.contains(&uid) {
                return err("Người này không còn trong nhóm");
            }
            g.creator_id = Some(uid.clone());
            g.admin_ids.retain(|a| *a != uid && a != ME);
            Ok(())
        })?;
        let name = self.names(std::slice::from_ref(&uid));
        self.system_msg(
            &gid,
            ThreadKind::Group,
            format!("Bạn đã chuyển quyền trưởng nhóm cho {name}"),
        );
        self.group_changed(&gid);
        Ok(())
    }

    pub(super) async fn update_group_settings(
        self: Rc<Self>,
        gid: String,
        settings: GroupSettings,
    ) -> BResult<()> {
        self.admin_only(&gid)?;
        sleep(300).await;
        self.with_group(&gid, |g| {
            g.settings = Some(settings);
            Ok(())
        })?;
        self.group_changed(&gid);
        Ok(())
    }

    pub(super) async fn change_group_avatar(
        self: Rc<Self>,
        gid: String,
        image: OutgoingFile,
    ) -> BResult<()> {
        let (role, s) = self.perms(&gid)?;
        if role == GroupRole::Member && s.lock_rename {
            return err("Chỉ trưởng/phó nhóm được đổi ảnh nhóm");
        }
        let url = avatar_url(&image)?;
        sleep(600).await;
        self.with_group(&gid, |g| {
            g.avatar_url = Some(url.clone());
            Ok(())
        })?;
        if let Some(t) = self
            .threads
            .borrow_mut()
            .iter_mut()
            .find(|t| t.conv.id == gid)
        {
            t.conv.avatar_url = Some(url);
        }
        self.system_msg(
            &gid,
            ThreadKind::Group,
            "Bạn đã đổi ảnh đại diện nhóm".into(),
        );
        self.group_changed(&gid);
        Ok(())
    }

    pub(super) async fn pending_members(self: Rc<Self>, gid: String) -> BResult<Vec<User>> {
        self.admin_only(&gid)?;
        sleep(250).await;
        let ids = self.pending.borrow().get(&gid).cloned().unwrap_or_default();
        Ok(ids.iter().filter_map(|id| self.user(id)).collect())
    }

    pub(super) async fn review_pending_members(
        self: Rc<Self>,
        gid: String,
        ids: Vec<String>,
        approve: bool,
    ) -> BResult<()> {
        self.admin_only(&gid)?;
        if ids.is_empty() {
            return Ok(());
        }
        sleep(400).await;
        if let Some(list) = self.pending.borrow_mut().get_mut(&gid) {
            list.retain(|id| !ids.contains(id));
        }
        if approve {
            self.with_group(&gid, |g| {
                for id in &ids {
                    if !g.member_ids.contains(id) {
                        g.member_ids.push(id.clone());
                        g.member_count += 1;
                    }
                }
                Ok(())
            })?;
            self.system_msg(
                &gid,
                ThreadKind::Group,
                format!("Bạn đã duyệt {} vào nhóm", self.names(&ids)),
            );
        }
        self.group_changed(&gid);
        Ok(())
    }

    pub(super) async fn group_link(self: Rc<Self>, gid: String) -> BResult<Option<String>> {
        self.perms(&gid)?;
        sleep(200).await;
        Ok(self.links.borrow().get(&gid).cloned())
    }

    pub(super) async fn set_group_link(
        self: Rc<Self>,
        gid: String,
        enabled: bool,
    ) -> BResult<Option<String>> {
        self.admin_only(&gid)?;
        sleep(350).await;
        let link = if enabled {
            let link = format!("https://zalo.me/g/mock{:04}", self.next());
            self.links.borrow_mut().insert(gid.clone(), link.clone());
            Some(link)
        } else {
            self.links.borrow_mut().remove(&gid);
            None
        };
        self.emit(AppEvent::GroupChanged { group_id: gid });
        Ok(link)
    }

    pub(super) async fn disperse_group(self: Rc<Self>, gid: String) -> BResult<()> {
        self.owner_only(&gid)?;
        sleep(600).await;
        self.groups.borrow_mut().retain(|g| g.id != gid);
        self.threads.borrow_mut().retain(|t| t.conv.id != gid);
        for l in self.labels.borrow_mut().iter_mut() {
            l.thread_ids.retain(|t| *t != gid);
        }
        if self.open.borrow().as_deref() == Some(gid.as_str()) {
            self.open.borrow_mut().take();
        }
        self.contacts_changed();
        Ok(())
    }

    // ------------------------------------------------------------ bảng tin, thẻ phân loại

    pub(super) async fn group_board(self: Rc<Self>, gid: String) -> BResult<Vec<BoardItem>> {
        self.perms(&gid)?;
        sleep(250).await;
        Ok(self.boards.borrow().get(&gid).cloned().unwrap_or_default())
    }

    pub(super) async fn create_note(
        self: Rc<Self>,
        gid: String,
        title: String,
        pin: bool,
    ) -> BResult<()> {
        let title = title.trim().to_string();
        if title.is_empty() {
            return err("Hãy nhập nội dung ghi chú");
        }
        let (role, s) = self.perms(&gid)?;
        if role == GroupRole::Member && s.lock_create_note {
            return err("Chỉ trưởng/phó nhóm được tạo ghi chú trong nhóm này");
        }
        if pin && role == GroupRole::Member && s.admin_only_pin {
            return err("Chỉ trưởng/phó nhóm được ghim ghi chú");
        }
        sleep(400).await;
        let n = self.next();
        self.boards
            .borrow_mut()
            .entry(gid.clone())
            .or_default()
            .insert(
                0,
                BoardItem::Note {
                    id: format!("note{n}"),
                    title: title.clone(),
                    creator_id: Some(ME.into()),
                    created_at: Some(now()),
                },
            );
        let pinned = if pin {
            " và ghim lên đầu hội thoại"
        } else {
            ""
        };
        self.system_msg(
            &gid,
            ThreadKind::Group,
            format!("Bạn đã tạo ghi chú “{title}”{pinned}"),
        );
        self.emit(AppEvent::GroupChanged { group_id: gid });
        self.emit(AppEvent::ConversationsChanged);
        Ok(())
    }

    pub(super) fn labels(&self) -> Vec<Label> {
        self.labels.borrow().clone()
    }

    pub(super) async fn set_conversation_label(
        self: Rc<Self>,
        thread_id: String,
        label_id: Option<i64>,
    ) -> BResult<()> {
        if let Some(id) = label_id
            && !self.labels.borrow().iter().any(|l| l.id == id)
        {
            return err("Thẻ phân loại không còn tồn tại");
        }
        sleep(250).await;
        for l in self.labels.borrow_mut().iter_mut() {
            l.thread_ids.retain(|t| *t != thread_id);
            if Some(l.id) == label_id {
                l.thread_ids.push(thread_id.clone());
            }
        }
        self.emit(AppEvent::LabelsChanged);
        Ok(())
    }
}
