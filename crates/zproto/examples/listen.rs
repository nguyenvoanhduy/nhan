//! Nghe WebSocket bằng phiên đã lưu (**tài khoản Zalo phụ**), in số lượng event theo loại.
//!
//! ```text
//! cargo run -p zproto --example listen -- [số_giây=60]
//! ```
//!
//! Không in nội dung tin, tên, ID, cookie hay khoá.

#[path = "../tests/common/devstore.rs"]
mod devstore;

use std::collections::BTreeMap;
use std::time::Duration;

use tokio::time::{Instant, timeout_at};
use zproto::listen::ListenOptions;
use zproto::types::event::Event;

type R<T> = Result<T, Box<dyn std::error::Error>>;

fn kind(ev: &Event) -> String {
    match ev {
        Event::Message { thread_type, .. } => format!("message/{thread_type:?}"),
        Event::Undo { thread_type, .. } => format!("undo/{thread_type:?}"),
        Event::Reaction { thread_type, .. } => format!("reaction/{thread_type:?}"),
        Event::Typing(t) => format!("typing/{:?}", t.thread_type),
        Event::Seen(s) => format!("seen/{:?}", s.thread_type),
        Event::Delivered(d) => format!("delivered/{:?}", d.thread_type),
        Event::Group(g) => format!("group/{:?}", g.kind),
        Event::Friend(f) => format!("friend/{:?}", f.kind),
        Event::Unknown { cmd, sub_cmd, .. } => format!("unknown({cmd}/{sub_cmd})"),
        Event::Error { cmd, sub_cmd, .. } => format!("error({cmd}/{sub_cmd})"),
        Event::Disconnected { code, .. } => format!("disconnected({code})"),
        other => format!("{other:?}")
            .split([' ', '(', '{'])
            .next()
            .unwrap_or_default()
            .to_owned(),
    }
}

#[tokio::main]
async fn main() -> R<()> {
    let secs: u64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(60);
    let creds = devstore::load()?;
    let zalo = zproto::login_cookie(&creds).await?;
    let (listener, mut events) = zalo.listen(ListenOptions::default())?;
    let deadline = Instant::now() + Duration::from_secs(secs);
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    while let Ok(Some(ev)) = timeout_at(deadline, events.recv()).await {
        let k = kind(&ev);
        println!("[event] {k}");
        *counts.entry(k).or_default() += 1;
    }
    listener.stop();
    listener.join().await;
    for (k, n) in &counts {
        println!("{k}: {n}");
    }
    Ok(())
}
