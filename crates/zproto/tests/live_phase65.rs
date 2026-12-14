//! Test live Phase 6.5 — tài khoản PHỤ, chạy tay:
//! `cargo test -p zproto --test live_phase65 -- --ignored --nocapture --test-threads=1`.
//!
//! Chỉ gọi API **đọc** (getAliasList, getLabels, getListBoard, getPollDetail nếu có bình chọn,
//! getGroupLinkDetail, getPendingGroupMembers, getUserInfo / lastOnline / getRelatedFriendGroup
//! của mình và một người bạn sẵn có). Không gọi API thay đổi dữ liệu. Chỉ in số lượng / bool /
//! tên khoá JSON — không in tên, số điện thoại, ID, nội dung.

mod common;

use std::collections::BTreeSet;
use std::time::Duration;

use zproto::types::board::{BoardEntry, label_conv};

async fn pause() {
    tokio::time::sleep(Duration::from_millis(1500)).await;
}

async fn login() -> zproto::Zalo {
    let creds = common::devstore::load().expect("phiên đã lưu");
    zproto::login_cookie(&creds).await.expect("login cookie")
}

/// Mã lỗi Zalo (nếu là lỗi API) — không in thông điệp.
fn code(e: &zproto::Error) -> String {
    match e {
        zproto::Error::Api { code, .. } => format!("api {code}"),
        zproto::Error::Decode(_) => "decode".into(),
        zproto::Error::Http(_) => "http".into(),
        _ => "khác".into(),
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "cần phiên Zalo thật (tài khoản phụ)"]
async fn read_aliases_and_labels() {
    let zalo = login().await;

    pause().await;
    match zalo.get_alias_list(100, 1).await {
        Ok(a) => println!(
            "getAliasList: {} tên gợi nhớ, có updateTime={}",
            a.items.len(),
            a.update_time.is_some()
        ),
        Err(e) => println!("getAliasList lỗi: {}", code(&e)),
    }

    pause().await;
    let labels = zalo.get_labels().await.expect("getLabels");
    let convs: Vec<&String> = labels
        .label_data
        .iter()
        .flat_map(|l| &l.conversations)
        .collect();
    let (mut g, mut u, mut digits, mut other) = (0, 0, 0, 0);
    for c in &convs {
        if c.starts_with('g') {
            g += 1;
        } else if c.starts_with('u') {
            u += 1;
        } else if c.chars().all(|ch| ch.is_ascii_digit()) {
            digits += 1;
        } else {
            other += 1;
        }
    }
    let extra_keys: BTreeSet<&String> = labels
        .label_data
        .iter()
        .flat_map(|l| l.extra.keys())
        .collect();
    println!(
        "getLabels: {} thẻ, version={} có lastUpdateTime={} hội_thoại: g*={g} u*={u} số={digits} khác={other}; khoá lạ={extra_keys:?}",
        labels.label_data.len(),
        labels.version,
        labels.last_update_time.is_some()
    );
    // Kiểm tra parse ngược của chính hàm dùng trong core.
    for c in convs {
        let (id, _) = label_conv::parse(c);
        assert!(!id.is_empty());
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "cần phiên Zalo thật (tài khoản phụ)"]
async fn read_group_admin_and_board() {
    let zalo = login().await;
    let me = zalo.own_id().to_owned();

    pause().await;
    let ids = zalo
        .get_all_groups()
        .await
        .expect("getAllGroups")
        .group_ids();
    println!("getAllGroups: {} nhóm", ids.len());
    for gid in ids.iter().take(3) {
        pause().await;
        let info = zalo.get_group_info(&[gid]).await.expect("getGroupInfo");
        let Some(g) = info.grid_info_map.get(gid) else {
            continue;
        };
        let role = if g.creator_id.as_deref() == Some(me.as_str()) {
            "trưởng"
        } else if g.admin_ids.contains(&me) {
            "phó"
        } else {
            "thành viên"
        };
        println!(
            "nhóm: vai trò={role} có setting={} joinAppr={:?}",
            g.setting.is_some(),
            g.setting.as_ref().map(|s| s.join_appr)
        );

        pause().await;
        match zalo.get_list_board(gid, 1, 20).await {
            Ok(b) => {
                let (mut notes, mut pins, mut polls, mut unknown) = (0, 0, 0, 0);
                let mut pin_keys = BTreeSet::new();
                let mut first_poll = None;
                for it in &b.items {
                    match it.entry() {
                        BoardEntry::Note(_) => notes += 1,
                        BoardEntry::PinnedMessage(p) => {
                            pins += 1;
                            if let Some(o) = p.params.as_object() {
                                pin_keys.extend(o.keys().cloned());
                            }
                        }
                        BoardEntry::Poll(p) => {
                            polls += 1;
                            first_poll.get_or_insert(p.poll_id);
                        }
                        BoardEntry::Unknown { .. } => unknown += 1,
                    }
                }
                println!(
                    "  getListBoard: {} mục (ghi chú={notes} ghim={pins} bình chọn={polls} lạ={unknown}), count={:?}; khoá params tin ghim={pin_keys:?}",
                    b.items.len(),
                    b.count
                );
                if let Some(pid) = first_poll {
                    pause().await;
                    match zalo.get_poll_detail(pid).await {
                        Ok(p) => println!(
                            "  getPollDetail: {} phương án, closed={} có group_id={}",
                            p.options.len(),
                            p.closed,
                            p.group_id.is_some()
                        ),
                        Err(e) => println!("  getPollDetail lỗi: {}", code(&e)),
                    }
                }
            }
            Err(e) => println!("  getListBoard lỗi: {}", code(&e)),
        }

        pause().await;
        match zalo.get_group_link_detail(gid).await {
            Ok(l) => println!(
                "  getGroupLinkDetail: enabled={} có link={}",
                l.enabled,
                l.active_link().is_some()
            ),
            Err(e) => println!("  getGroupLinkDetail lỗi: {}", code(&e)),
        }

        pause().await;
        match zalo.get_pending_group_members(gid).await {
            Ok(p) => println!("  getPendingGroupMembers: {} người chờ", p.users.len()),
            Err(e) => println!("  getPendingGroupMembers lỗi: {}", code(&e)),
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "cần phiên Zalo thật (tài khoản phụ)"]
async fn read_profiles() {
    let zalo = login().await;
    let me = zalo.own_id().to_owned();

    pause().await;
    let info = zalo.get_user_info(&[&me]).await.expect("getUserInfo(mình)");
    let p = info.profile(&me);
    println!(
        "getUserInfo(mình): có={} gender={:?} có dob={} có sdob={} có status={} có cover={}",
        p.is_some(),
        p.and_then(|p| p.gender),
        p.and_then(|p| p.dob).is_some_and(|d| d != 0),
        p.and_then(|p| p.sdob.as_deref())
            .is_some_and(|s| !s.is_empty()),
        p.and_then(|p| p.status.as_deref())
            .is_some_and(|s| !s.is_empty()),
        p.and_then(|p| p.cover.as_deref())
            .is_some_and(|s| !s.is_empty()),
    );
    if let Some(sdob) = p.and_then(|p| p.sdob.as_deref()) {
        // Chỉ in hình dạng (chữ số → 9), không in giá trị.
        let shape: String = sdob
            .chars()
            .map(|c| if c.is_ascii_digit() { '9' } else { c })
            .collect();
        println!("  dạng sdob: {shape:?}");
    }

    pause().await;
    let friends = zalo.get_all_friends().await.expect("getAllFriends");
    println!("getAllFriends: {} bạn", friends.len());
    let Some(f) = friends.first() else { return };
    let fid = f.user_id.clone();

    pause().await;
    let info = zalo.get_user_info(&[&fid]).await.expect("getUserInfo(bạn)");
    let p = info.profile(&fid);
    println!(
        "getUserInfo(bạn): có={} isFr={:?} isBlocked={:?} có dob={} unchanged={}",
        p.is_some(),
        p.and_then(|p| p.is_fr),
        p.and_then(|p| p.is_blocked),
        p.and_then(|p| p.dob).is_some_and(|d| d != 0),
        info.unchanged_profiles.len()
    );

    pause().await;
    match zalo.last_online(&fid).await {
        Ok(l) => println!(
            "lastOnline(bạn): có thời điểm={} show={:?}",
            l.last_online.is_some_and(|t| t > 0),
            l.settings.show_online_status
        ),
        Err(e) => println!("lastOnline(bạn) lỗi: {}", code(&e)),
    }

    pause().await;
    match zalo.get_related_friend_group(&[&fid]).await {
        Ok(r) => println!(
            "getRelatedFriendGroup(bạn): có mục={} số nhóm chung={}",
            r.group_relateds.contains_key(&fid),
            r.group_relateds.get(&fid).map_or(0, Vec::len)
        ),
        Err(e) => println!("getRelatedFriendGroup lỗi: {}", code(&e)),
    }
}
