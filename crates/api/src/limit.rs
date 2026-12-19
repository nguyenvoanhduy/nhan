//! Giới hạn số tin gửi qua API trong một cửa sổ trượt 60 giây (cộng mọi hội thoại).
//! Chồng lên giới hạn của `nhan-core` (1 tin/giây/hội thoại, 4 tin/giây toàn cục).

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_secs(60);

#[derive(Debug)]
pub(crate) struct SendCap {
    max: usize,
    sent: Mutex<VecDeque<Instant>>,
}

impl SendCap {
    pub(crate) fn per_minute(max: usize) -> Self {
        Self {
            max: max.max(1),
            sent: Mutex::new(VecDeque::new()),
        }
    }

    /// Lấy một lượt gửi; hết lượt → `Err(số giây nên chờ)`.
    pub(crate) fn try_take(&self) -> Result<(), u64> {
        self.try_take_at(Instant::now())
    }

    fn try_take_at(&self, now: Instant) -> Result<(), u64> {
        let mut sent = self.sent.lock().unwrap_or_else(|e| e.into_inner());
        while sent
            .front()
            .is_some_and(|t| now.saturating_duration_since(*t) >= WINDOW)
        {
            sent.pop_front();
        }
        if sent.len() >= self.max {
            let oldest = *sent.front().expect("đầy nên có phần tử");
            let wait = WINDOW.saturating_sub(now.saturating_duration_since(oldest));
            return Err(wait.as_secs().max(1));
        }
        sent.push_back(now);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn het_luot_roi_hoi_lai_sau_mot_phut() {
        let cap = SendCap::per_minute(3);
        let t0 = Instant::now();
        for _ in 0..3 {
            cap.try_take_at(t0).unwrap();
        }
        let wait = cap.try_take_at(t0 + Duration::from_secs(10)).unwrap_err();
        assert_eq!(wait, 50);
        cap.try_take_at(t0 + Duration::from_secs(60)).unwrap();
    }
}
