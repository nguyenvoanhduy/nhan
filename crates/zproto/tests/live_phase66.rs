//! Nghiên cứu Phase 6.6 (chỉ đọc) — tài khoản PHỤ, chạy tay:
//! `cargo test -p zproto --test live_phase66 -- --ignored --nocapture --test-threads=1`.
//!
//! Lần chạy đầu (2026-12-14, bản chỉ in số tin/cờ): OK, 6 tin, hasMore=0, error=0 — xem
//! `docs/protocol-notes.md` mục 7.6. Bản này in thêm cờ kiểm chứng (tin thuộc đúng cặp
//! mình–bạn, tuổi tin cũ nhất, loại tin) cho lần chạy tay tiếp theo.
//!
//! Thử MỘT lần `getCloudMessage` (`group_cloud_message[0]/api/cm/getrecentv2`, `isOA: 1`) với id
//! của một người bạn (hội thoại 1-1) để xem kho tin "cloud" có trả lịch sử 1-1 không (giống
//! cách "Cloud của tôi" dùng `isOA`). Chỉ HTTP, không WebSocket. Chỉ in số lượng / cờ / mã lỗi —
//! không in tên, ID, nội dung. Không gọi API gửi / thay đổi dữ liệu.

mod common;

use std::time::Duration;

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
async fn one_to_one_history_via_cloud_message() {
    let creds = common::devstore::load().expect("phiên đã lưu");
    let zalo = zproto::login_cookie(&creds).await.expect("login cookie");
    tokio::time::sleep(Duration::from_millis(1500)).await;

    let friends = zalo.get_all_friends().await.expect("getAllFriends");
    println!("bạn bè: {}", friends.len());
    let own = zalo.own_id().to_owned();
    let Some(friend) = friends.iter().find(|f| f.user_id != own) else {
        println!("không có bạn để thử");
        return;
    };
    tokio::time::sleep(Duration::from_millis(1500)).await;

    match zalo
        .get_cloud_message(&friend.user_id, None, false, true, &[])
        .await
    {
        Ok(p) => {
            println!(
                "getCloudMessage(1-1, isOA): OK, {} tin, hasMore={}, isOld={}, isFiltered={}, error={:?}",
                p.group_msgs.len(),
                p.has_more,
                p.is_old,
                p.is_filtered,
                p.error
            );
            // Kiểm chứng (chỉ cờ/số): tin có thuộc đúng hội thoại 1-1 này không, cũ tới đâu.
            let me_or_friend = |id: &str| id == own || id == friend.user_id || id == "0";
            let in_thread = p
                .group_msgs
                .iter()
                .filter(|m| me_or_friend(&m.uid_from) && me_or_friend(&m.id_to))
                .count();
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            let oldest_days = p
                .group_msgs
                .iter()
                .filter_map(|m| m.ts.parse::<i64>().ok())
                .min()
                .map(|t| (now_ms - t) / 86_400_000);
            let mut types: Vec<&str> = p.group_msgs.iter().map(|m| m.msg_type.as_str()).collect();
            types.sort_unstable();
            types.dedup();
            println!(
                "  thuộc hội thoại 1-1 này: {in_thread}/{}; tin cũ nhất cách đây {:?} ngày; loại: {types:?}",
                p.group_msgs.len(),
                oldest_days
            );
        }
        Err(e) => println!("getCloudMessage(1-1, isOA): lỗi {}", code(&e)),
    }
}
