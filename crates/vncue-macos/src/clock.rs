//! 计时用的单调时钟。不受用户改时间和网络校时影响，睡眠期间照常走动。

use vncue_core::model::Millis;

/// 从开机算起的毫秒数，只能互相比较，不能换算成日期。
pub fn millis() -> Millis {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // `Instant` 在睡眠期间停走，这里需要包含睡眠时间。
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC_RAW, &mut t) };
    t.tv_sec as Millis * 1_000 + t.tv_nsec as Millis / 1_000_000
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    #[test]
    fn moves_with_real_time_but_is_not_the_wall_clock() {
        let start = millis();
        std::thread::sleep(Duration::from_millis(30));
        let passed = millis() - start;
        assert!((30..5_000).contains(&passed), "{passed}");
        let wall = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as Millis;
        assert!(millis() < wall / 2, "系统时间改变时不应跟着变");
    }
}
