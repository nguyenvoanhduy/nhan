//! Kiểm tra bản mới với GitHub thật (chỉ api.github.com, không đụng Zalo).
//! Chạy tay: `cargo test -p nhan-core --test update_live -- --ignored`

#[tokio::test]
#[ignore = "gọi mạng thật (api.github.com)"]
async fn latest_release_is_newer_than_0_0_1() {
    let found = nhan_core::update::check_latest("0.0.1").await.unwrap();
    let info = found.expect("phải thấy bản phát hành > 0.0.1");
    assert!(
        info.url
            .starts_with("https://github.com/nguyenvoanhduy/nhan/releases/")
    );
    // Bản đang chạy mới hơn mọi bản đã phát hành → không báo.
    assert!(
        nhan_core::update::check_latest("999.0.0")
            .await
            .unwrap()
            .is_none()
    );
}
