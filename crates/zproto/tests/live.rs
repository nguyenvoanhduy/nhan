//! Test live với Zalo thật — tài khoản PHỤ, chạy tay:
//! `cargo run -p zproto --example live -- login` (một lần), rồi
//! `cargo test -p zproto --test live -- --ignored`.

mod common;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "cần phiên Zalo thật (tài khoản phụ)"]
async fn relogin_with_saved_cookie() {
    let creds = common::devstore::load().expect("phiên đã lưu");
    let zalo = zproto::login_cookie(&creds).await.expect("login cookie");
    assert!(!zalo.own_id().is_empty());
    let me = zalo.fetch_account_info().await.expect("fetchAccountInfo");
    assert!(!me.display_name.is_empty());
    zalo.keep_alive().await.expect("keepAlive");
    common::devstore::save(&zalo.credentials().unwrap()).unwrap();
}
