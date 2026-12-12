//! Test live danh bạ/nhóm/tiện ích — tài khoản PHỤ, chạy tay:
//! `cargo test -p zproto --test live_contacts -- --ignored --test-threads=1`.
//!
//! Chỉ gọi API **đọc**. Không gọi API thay đổi dữ liệu (kết bạn, nhóm, ghim, tắt thông báo).
//! Chỉ in số lượng/bool — không in tên, số điện thoại, ID, avatar của người khác.

mod common;

use std::time::Duration;

/// Giãn nhịp giữa các request.
async fn pause() {
    tokio::time::sleep(Duration::from_millis(1500)).await;
}

async fn login() -> zproto::Zalo {
    let creds = common::devstore::load().expect("phiên đã lưu");
    zproto::login_cookie(&creds).await.expect("login cookie")
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "cần phiên Zalo thật (tài khoản phụ)"]
async fn read_contacts() {
    let zalo = login().await;
    let me = zalo.own_id().to_owned();

    pause().await;
    let friends = zalo.get_all_friends().await.expect("getAllFriends");
    println!("getAllFriends: {} bạn", friends.len());
    assert!(friends.iter().all(|u| !u.user_id.is_empty()));

    pause().await;
    let info = zalo.get_user_info(&[&me]).await.expect("getUserInfo");
    println!(
        "getUserInfo(mình): changed={} unchanged={} có hồ sơ={}",
        info.changed_profiles.len(),
        info.unchanged_profiles.len(),
        info.profile(&me).is_some()
    );

    pause().await;
    // Live 2026-12-12: endpoint trả HTTP 404 (có vẻ Zalo đã gỡ) → chỉ ghi nhận, không fail.
    match zalo.get_friend_onlines().await {
        Ok(onlines) => println!(
            "getFriendOnlines: {} online, {} predefine",
            onlines.onlines.len(),
            onlines.predefine.len()
        ),
        Err(e) => println!("getFriendOnlines lỗi (bỏ qua): {e}"),
    }

    pause().await;
    let last = zalo.last_online(&me).await.expect("lastOnline");
    println!(
        "lastOnline(mình): có thời điểm={} show_online_status={:?}",
        last.last_online.is_some(),
        last.settings.show_online_status
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "cần phiên Zalo thật (tài khoản phụ)"]
async fn read_groups() {
    let zalo = login().await;

    pause().await;
    let groups = zalo.get_all_groups().await.expect("getAllGroups");
    let ids = groups.group_ids();
    println!("getAllGroups: {} nhóm", ids.len());

    if let Some(first) = ids.first() {
        pause().await;
        let info = zalo.get_group_info(&[first]).await.expect("getGroupInfo");
        let g = info.grid_info_map.get(first);
        println!(
            "getGroupInfo(1 nhóm): có thông tin={} số thành viên>0={} memberIds={} currentMems={}",
            g.is_some(),
            g.and_then(|g| g.total_member).is_some_and(|n| n > 0),
            g.map_or(0, |g| g.member_ids.len()),
            g.map_or(0, |g| g.current_mems.len()),
        );
        assert!(g.is_some());
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "cần phiên Zalo thật (tài khoản phụ)"]
async fn read_misc() {
    let zalo = login().await;

    pause().await;
    let pins = zalo
        .get_pin_conversations()
        .await
        .expect("getPinConversations");
    println!(
        "getPinConversations: {} ghim ({} hợp lệ)",
        pins.conversations.len(),
        pins.threads().len()
    );

    pause().await;
    let stickers = zalo.get_stickers("hi").await.expect("getStickers");
    println!("getStickers(\"hi\"): {} sticker", stickers.len());
}
