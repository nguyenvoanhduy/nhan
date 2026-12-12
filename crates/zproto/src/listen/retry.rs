//! Chính sách reconnect và ping lấy từ `settings.features.socket` (`docs/protocol-notes.md` mục 5.7).

use std::collections::HashMap;
use std::time::Duration;

use serde_json::Value;

/// Chu kỳ ping khi `settings` thiếu `ping_interval` (zca-js không có giá trị mặc định).
pub(crate) const DEFAULT_PING_INTERVAL: Duration = Duration::from_secs(180);
/// Không ping dày hơn mức này dù settings nói gì.
const MIN_PING_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq)]
struct RetryState {
    count: u32,
    max: u32,
    /// Thời gian chờ (ms) cho lần thử thứ 1, 2, ...; hết mảng thì dùng phần tử cuối.
    times: Vec<u64>,
}

/// Mục `retries` mà Zalo Web dùng khi không tới được server; listener dùng cho mọi lần đóng
/// bất thường (code < 3000, khác 1000: lỗi mạng, 1006, bắt tay thất bại...).
pub(crate) const NETWORK_KEY: &str = "cannot_reach_server";

/// Trạng thái reconnect của một listener.
#[derive(Debug, Clone)]
pub(crate) struct RetryPolicy {
    close_and_retry_codes: Vec<u16>,
    rotate_error_codes: Vec<u16>,
    /// Khoá: close code dạng chuỗi (`"3003"`) hoặc tên lý do phía client (`"cannot_reach_server"`).
    retries: HashMap<String, RetryState>,
    pub(crate) ping_interval: Duration,
}

fn codes(v: Option<&Value>) -> Vec<u16> {
    v.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|c| match c {
                    Value::Number(n) => n.as_u64(),
                    Value::String(s) => s.parse().ok(),
                    _ => None,
                })
                .filter_map(|c| u16::try_from(c).ok())
                .collect()
        })
        .unwrap_or_default()
}

fn ms(v: &Value) -> Option<u64> {
    match v {
        Value::Number(n) => n.as_u64().or_else(|| n.as_f64().map(|f| f.max(0.0) as u64)),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

/// Đóng bất thường (không phải do ứng dụng Zalo chủ động): thử lại theo [`NETWORK_KEY`].
pub(crate) fn is_abnormal(code: u16) -> bool {
    code != 1000 && code < 3000
}

fn network_fallback() -> RetryState {
    RetryState {
        count: 0,
        max: 8,
        times: vec![2_000, 3_000, 5_000, 8_000],
    }
}

impl RetryPolicy {
    /// Đọc từ `Session::settings` (toàn bộ object settings).
    pub(crate) fn from_settings(settings: &Value) -> Self {
        let socket = settings
            .pointer("/features/socket")
            .filter(|s| s.is_object());
        let mut retries = HashMap::new();
        if let Some(map) = socket
            .and_then(|s| s.get("retries"))
            .and_then(Value::as_object)
        {
            for (key, r) in map {
                let times = match r.get("times") {
                    Some(Value::Array(a)) => a.iter().filter_map(ms).collect(),
                    Some(v) => ms(v).into_iter().collect(),
                    None => Vec::new(),
                };
                let max = r.get("max").and_then(ms).unwrap_or(0);
                retries.insert(
                    key.clone(),
                    RetryState {
                        count: 0,
                        max: u32::try_from(max).unwrap_or(u32::MAX),
                        times,
                    },
                );
            }
        }
        // Thiếu hoặc `max` = 0 → vẫn phải tự nối lại khi rớt mạng.
        let net = retries
            .entry(NETWORK_KEY.to_owned())
            .or_insert_with(network_fallback);
        if net.max == 0 || net.times.is_empty() {
            *net = network_fallback();
        }
        let ping_interval = socket
            .and_then(|s| s.get("ping_interval"))
            .and_then(ms)
            .filter(|&v| v > 0)
            .map(Duration::from_millis)
            .unwrap_or(DEFAULT_PING_INTERVAL)
            .max(MIN_PING_INTERVAL);
        Self {
            close_and_retry_codes: codes(socket.and_then(|s| s.get("close_and_retry_codes"))),
            rotate_error_codes: codes(socket.and_then(|s| s.get("rotate_error_codes"))),
            retries,
            ping_interval,
        }
    }

    /// `canRetry`: thời gian chờ trước lần thử tiếp theo cho `code`, hoặc `None` nếu không thử.
    /// Tăng bộ đếm tương ứng.
    ///
    /// - `code` thuộc `close_and_retry_codes` → dùng `retries[code]` (thiếu mục → không thử;
    ///   zca-js sẽ lỗi ở đây).
    /// - Đóng bất thường ([`is_abnormal`], vd. 1006 — Zalo không liệt kê) → `retries[NETWORK_KEY]`.
    /// - Còn lại → không thử.
    pub(crate) fn next_delay(&mut self, code: u16) -> Option<Duration> {
        let key = if self.close_and_retry_codes.contains(&code) {
            code.to_string()
        } else if is_abnormal(code) {
            NETWORK_KEY.to_owned()
        } else {
            return None;
        };
        let state = self.retries.get_mut(&key)?;
        if state.count >= state.max {
            return None;
        }
        state.count += 1;
        let idx = state.count as usize - 1;
        let delay = state
            .times
            .get(idx)
            .or_else(|| state.times.last())
            .copied()
            .unwrap_or(0);
        Some(Duration::from_millis(delay))
    }

    /// `shouldRotate`: chuyển sang URL WS kế tiếp? (code thuộc `rotate_error_codes` hoặc đóng
    /// bất thường, và còn URL chưa dùng.)
    pub(crate) fn should_rotate(&self, code: u16, rotate_count: usize, url_count: usize) -> bool {
        (self.rotate_error_codes.contains(&code) || is_abnormal(code))
            && rotate_count + 1 < url_count
    }

    /// Kết nối đã ổn định một thời gian → đặt lại bộ đếm.
    ///
    /// Khác zca-js (không bao giờ đặt lại): app desktop chạy nhiều ngày, mất mạng nhiều lần
    /// thì vẫn phải tự nối lại được.
    pub(crate) fn reset_counts(&mut self) {
        for s in self.retries.values_mut() {
            s.count = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Rút gọn từ settings thật (2026-12).
    fn settings() -> Value {
        json!({"features": {"socket": {
            "ping_interval": 60000,
            "close_and_retry_codes": [5008, 3003, 3000, 4002, 4000],
            "rotate_error_codes": [5011, 5008],
            "retries": {
                "3003": {"max": 3, "times": [1000, 2000]},
                "4002": {"times": 1000},
                "5008": {"max": 1, "times": 500},
                "cannot_reach_server": {"max": 2, "times": [2000, 3000]},
                "no_network": {"times": [3000]}
            }
        }}})
    }

    #[test]
    fn delays_follow_times_then_last() {
        let mut p = RetryPolicy::from_settings(&settings());
        assert_eq!(p.ping_interval, Duration::from_secs(60));
        assert_eq!(p.next_delay(3003), Some(Duration::from_millis(1000)));
        assert_eq!(p.next_delay(3003), Some(Duration::from_millis(2000)));
        assert_eq!(p.next_delay(3003), Some(Duration::from_millis(2000)));
        assert_eq!(p.next_delay(3003), None, "hết max");
        p.reset_counts();
        assert_eq!(p.next_delay(3003), Some(Duration::from_millis(1000)));
        assert_eq!(p.next_delay(5008), Some(Duration::from_millis(500)));
        assert_eq!(p.next_delay(5008), None);
    }

    #[test]
    fn missing_max_or_entry_means_no_retry() {
        let mut p = RetryPolicy::from_settings(&settings());
        assert_eq!(p.next_delay(4002), None, "max mặc định 0");
        assert_eq!(
            p.next_delay(4000),
            None,
            "có trong close_and_retry_codes nhưng thiếu retries"
        );
        assert_eq!(p.next_delay(1000), None, "đóng bình thường");
        assert_eq!(p.next_delay(4999), None, "không nằm trong danh sách");
    }

    #[test]
    fn abnormal_uses_network_entry() {
        let mut p = RetryPolicy::from_settings(&settings());
        assert_eq!(p.next_delay(1006), Some(Duration::from_millis(2000)));
        assert_eq!(p.next_delay(1011), Some(Duration::from_millis(3000)));
        assert_eq!(p.next_delay(1006), None, "dùng chung bộ đếm, hết max");
    }

    #[test]
    fn rotate() {
        let p = RetryPolicy::from_settings(&settings());
        assert!(p.should_rotate(5008, 0, 2));
        assert!(p.should_rotate(1006, 0, 2));
        assert!(!p.should_rotate(5008, 1, 2), "hết URL");
        assert!(!p.should_rotate(3003, 0, 2));
    }

    #[test]
    fn fallback_without_settings() {
        let mut p = RetryPolicy::from_settings(&Value::Null);
        assert_eq!(p.ping_interval, DEFAULT_PING_INTERVAL);
        assert_eq!(p.next_delay(1006), Some(Duration::from_millis(2000)));
        assert!(p.next_delay(1000).is_none());
        assert!(p.next_delay(3003).is_none());
        let tiny =
            RetryPolicy::from_settings(&json!({"features": {"socket": {"ping_interval": 1}}}));
        assert_eq!(tiny.ping_interval, MIN_PING_INTERVAL);
    }
}
