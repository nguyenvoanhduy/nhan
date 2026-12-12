//! Giới hạn tốc độ gửi: tối thiểu `min_interval` giữa hai lần gửi trong cùng một hội thoại,
//! và `global_interval` giữa hai lần gửi bất kỳ. Nhắn không phải công cụ gửi hàng loạt.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use tokio::time::Instant;

#[derive(Debug)]
pub struct RateLimiter {
    per_thread: Duration,
    global: Duration,
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    next_thread: HashMap<String, Instant>,
    next_global: Option<Instant>,
}

impl RateLimiter {
    /// Mặc định: 1 tin/giây/hội thoại, 4 tin/giây toàn cục.
    pub const DEFAULT_PER_THREAD: Duration = Duration::from_millis(1000);
    pub const DEFAULT_GLOBAL: Duration = Duration::from_millis(250);

    pub fn new(per_thread: Duration, global: Duration) -> Self {
        Self {
            per_thread,
            global,
            state: Mutex::new(State::default()),
        }
    }

    /// Đặt chỗ cho một lần gửi vào `thread_id`; trả về thời điểm được phép gửi.
    fn reserve(&self, thread_id: &str, now: Instant) -> Instant {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let at = [
            Some(now),
            st.next_thread.get(thread_id).copied(),
            st.next_global,
        ]
        .into_iter()
        .flatten()
        .max()
        .unwrap_or(now);
        st.next_thread
            .insert(thread_id.to_owned(), at + self.per_thread);
        st.next_global = Some(at + self.global);
        // Dọn các hội thoại đã hết hạn chờ để map không phình.
        st.next_thread.retain(|_, t| *t > now);
        at
    }

    /// Chờ tới lượt gửi vào `thread_id`.
    pub async fn acquire(&self, thread_id: &str) {
        let at = self.reserve(thread_id, Instant::now());
        tokio::time::sleep_until(at).await;
    }
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self::new(Self::DEFAULT_PER_THREAD, Self::DEFAULT_GLOBAL)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spaces_out_same_thread_and_global() {
        let rl = RateLimiter::new(Duration::from_secs(1), Duration::from_millis(100));
        let t0 = Instant::now();
        assert_eq!(rl.reserve("a", t0), t0);
        assert_eq!(rl.reserve("a", t0), t0 + Duration::from_secs(1));
        // Hội thoại khác chỉ chờ khoảng toàn cục sau lần đặt trước.
        assert_eq!(
            rl.reserve("b", t0),
            t0 + Duration::from_secs(1) + Duration::from_millis(100)
        );
        // Sau khi chờ đủ lâu thì gửi ngay.
        let later = t0 + Duration::from_secs(10);
        assert_eq!(rl.reserve("a", later), later);
    }

    #[tokio::test(start_paused = true)]
    async fn acquire_waits() {
        let rl = RateLimiter::new(Duration::from_secs(2), Duration::ZERO);
        let start = Instant::now();
        rl.acquire("x").await;
        rl.acquire("x").await;
        assert!(Instant::now() - start >= Duration::from_secs(2));
    }
}
