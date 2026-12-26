//! 单条路径的健康度：连续两次失败降级，连续两次成功恢复。

use crate::model::{Millis, Outcome, ProbeError};
use std::collections::VecDeque;

const KEEP: usize = 60;
const FRESH: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// 还没有结论。
    Checking,
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub at: Millis,
    pub micros: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct Health {
    status: Status,
    fails: u8,
    oks: u8,
    samples: VecDeque<Sample>,
    pub last_error: Option<ProbeError>,
}

impl Default for Health {
    fn default() -> Self {
        Self { status: Status::Checking, fails: 0, oks: 0, samples: VecDeque::new(), last_error: None }
    }
}

impl Health {
    pub fn record(&mut self, at: Millis, outcome: Outcome) {
        let micros = match outcome {
            Outcome::Ok { micros } => {
                self.oks = self.oks.saturating_add(1);
                self.fails = 0;
                self.last_error = None;
                if self.status == Status::Checking || self.oks >= 2 {
                    self.status = Status::Up;
                }
                Some(micros)
            }
            Outcome::Err(error) => {
                self.fails = self.fails.saturating_add(1);
                self.oks = 0;
                self.last_error = Some(error);
                // 对方明确拒绝或系统路由不符时，重试不会改变结论。
                let certain = matches!(error, ProbeError::Refused | ProbeError::RouteMismatch);
                if self.fails >= 2 || certain {
                    self.status = Status::Down;
                }
                None
            }
        };
        self.samples.push_back(Sample { at, micros });
        while self.samples.len() > KEEP {
            self.samples.pop_front();
        }
    }

    pub fn status(&self) -> Status {
        self.status
    }

    /// 已经失败一次、需要尽快复测才能下结论。
    pub fn needs_confirmation(&self) -> bool {
        (self.fails == 1 && self.status != Status::Down) || (self.oks == 1 && self.status == Status::Down)
    }

    pub fn consecutive_oks(&self) -> u8 {
        self.oks
    }

    pub fn consecutive_fails(&self) -> u8 {
        self.fails
    }

    pub fn last_at(&self) -> Option<Millis> {
        self.samples.back().map(|s| s.at)
    }

    /// 最近一次有效样本。
    pub fn latest_micros(&self) -> Option<u64> {
        self.samples.iter().rev().find_map(|s| s.micros)
    }

    pub fn samples(&self) -> impl Iterator<Item = &Sample> {
        self.samples.iter()
    }

    /// 同级线路比较用的分数，越小越好：成功率优先，其次中位数加抖动。
    pub fn score(&self) -> u64 {
        let recent: Vec<_> = self.samples.iter().rev().take(FRESH).collect();
        let mut ok: Vec<u64> = recent.iter().filter_map(|s| s.micros).collect();
        if ok.is_empty() {
            return u64::MAX;
        }
        ok.sort_unstable();
        let median = ok[ok.len() / 2];
        let jitter = ok.iter().map(|m| m.abs_diff(median)).sum::<u64>() / ok.len() as u64;
        let failed = (recent.len() - ok.len()) as u64;
        median + jitter + failed * 200_000 / recent.len() as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: Outcome = Outcome::Ok { micros: 1_000 };
    const LOST: Outcome = Outcome::Err(ProbeError::Timeout);

    #[test]
    fn needs_two_failures_to_go_down_and_two_successes_to_recover() {
        let mut h = Health::default();
        h.record(1, OK);
        assert_eq!(h.status(), Status::Up);
        h.record(2, LOST);
        assert_eq!(h.status(), Status::Up);
        assert!(h.needs_confirmation());
        h.record(3, LOST);
        assert_eq!(h.status(), Status::Down);
        h.record(4, OK);
        assert_eq!(h.status(), Status::Down);
        h.record(5, OK);
        assert_eq!(h.status(), Status::Up);
    }

    #[test]
    fn refusal_is_conclusive() {
        let mut h = Health::default();
        h.record(1, OK);
        h.record(2, Outcome::Err(ProbeError::Refused));
        assert_eq!(h.status(), Status::Down);
    }

    #[test]
    fn score_prefers_steady_over_flaky() {
        let (mut steady, mut flaky) = (Health::default(), Health::default());
        for i in 0..8 {
            steady.record(i, Outcome::Ok { micros: 5_000 });
            flaky.record(i, if i % 2 == 0 { Outcome::Ok { micros: 1_000 } } else { LOST });
        }
        assert!(steady.score() < flaky.score());
    }
}
