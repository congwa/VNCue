//! 菜单栏图标：圆点、连线和显示器。逐帧渲染为模板图片，由系统配色。

use std::time::Duration;
use vncue_core::view::Glyph;

/// 画布 32×22 点，按三倍像素渲染，在普通屏和视网膜屏上都清晰。
const POINTS: (usize, usize) = (32, 22);
const SCALE: usize = 3;
pub const WIDTH: u32 = (POINTS.0 * SCALE) as u32;
pub const HEIGHT: u32 = (POINTS.1 * SCALE) as u32;

const FRAMES: u32 = 12;
const STROKE: f32 = 1.6;

/// 一种状态的动画安排。`loops` 为空表示持续到状态改变。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Motion {
    pub frame: Duration,
    pub loops: Option<u32>,
}

/// 静止的状态返回空，不需要计时器。
pub fn motion(glyph: Glyph) -> Option<Motion> {
    let of = |ms: u64, loops| Some(Motion { frame: Duration::from_millis(ms / u64::from(FRAMES)), loops });
    match glyph {
        Glyph::Identifying => of(1_050, None),
        Glyph::Opening => of(1_000, None),
        Glyph::Dropped => of(1_000, Some(2)),
        Glyph::Attention => of(1_000, Some(3)),
        Glyph::Wired | Glyph::Wireless | Glyph::Offline => None,
    }
}

/// 第 `n` 帧，超过设定次数后返回空。
pub fn frame(glyph: Glyph, n: u32) -> Option<Vec<u8>> {
    let loops = motion(glyph)?.loops;
    if loops.is_some_and(|l| n >= l * FRAMES) {
        return None;
    }
    Some(render(glyph, Some((n % FRAMES) as f32 / FRAMES as f32)))
}

pub fn still(glyph: Glyph) -> Vec<u8> {
    render(glyph, None)
}

struct Canvas(Vec<f32>);

impl Canvas {
    /// `distance` 为到图形边缘的有符号距离，内部为负。
    fn fill(&mut self, opacity: f32, distance: impl Fn(f32, f32) -> f32) {
        let (w, scale) = (WIDTH as usize, SCALE as f32);
        // 图形按 30×16 的坐标绘制，居中放进画布。
        let (ox, oy) = ((POINTS.0 as f32 - 30.0) / 2.0, (POINTS.1 as f32 - 16.0) / 2.0);
        for (i, a) in self.0.iter_mut().enumerate() {
            let x = ((i % w) as f32 + 0.5) / scale - ox;
            let y = ((i / w) as f32 + 0.5) / scale - oy;
            let cover = (0.5 - distance(x, y) * scale).clamp(0.0, 1.0) * opacity;
            *a = 1.0 - (1.0 - *a) * (1.0 - cover);
        }
    }

    fn dot(&mut self, cx: f32, cy: f32, r: f32, opacity: f32) {
        self.fill(opacity, |x, y| (x - cx).hypot(y - cy) - r);
    }

    fn line(&mut self, a: (f32, f32), b: (f32, f32), opacity: f32) {
        self.fill(opacity, |x, y| {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let t = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
            (x - a.0 - t * dx).hypot(y - a.1 - t * dy) - STROKE / 2.0
        });
    }

    fn rect(&mut self, (l, t, w, h): (f32, f32, f32, f32), r: f32, outline: bool, opacity: f32) {
        let (cx, cy) = (l + w / 2.0, t + h / 2.0);
        self.fill(opacity, |x, y| {
            let (qx, qy) = ((x - cx).abs() - w / 2.0 + r, (y - cy).abs() - h / 2.0 + r);
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
            if outline { d.abs() - STROKE / 2.0 } else { d }
        });
    }
}

const DOTS: [f32; 3] = [9.0, 12.2, 15.4];

fn render(glyph: Glyph, phase: Option<f32>) -> Vec<u8> {
    let mut c = Canvas(vec![0.0; (WIDTH * HEIGHT) as usize]);
    let base = if glyph == Glyph::Offline { 0.38 } else { 1.0 };
    c.dot(3.8, 8.0, 2.7, base);
    c.rect((18.6, 3.0, 10.0, 8.0), 2.2, true, base);
    c.line((21.4, 13.6), (25.8, 13.6), base);
    let blink = phase.map_or(1.0, |t| 0.56 + 0.44 * (t * std::f32::consts::TAU).cos());
    match glyph {
        Glyph::Wired => c.line((8.0, 8.0), (17.8, 8.0), 1.0),
        Glyph::Wireless => DOTS.iter().for_each(|x| c.dot(*x, 8.0, 1.15, 1.0)),
        Glyph::Identifying => {
            for (i, x) in DOTS.iter().enumerate() {
                // 三个点依次亮起；静态时用递增的深浅区别于无线。
                let opacity = match phase {
                    Some(t) => {
                        let t = (t - i as f32 * 0.19).rem_euclid(1.0);
                        let level = if t < 0.25 { t / 0.25 } else { (1.0 - (t - 0.25) / 0.45).max(0.0) };
                        0.18 + 0.82 * level
                    }
                    None => [0.25, 0.55, 1.0][i],
                };
                c.dot(*x, 8.0, 1.15, opacity);
            }
        }
        Glyph::Opening => {
            c.line((8.0, 8.0), (17.8, 8.0), 1.0);
            c.rect((20.4, 4.8, 6.4, 4.4), 1.0, false, blink);
        }
        Glyph::Dropped => {
            c.line((8.0, 8.0), (10.2, 8.0), blink);
            c.line((15.4, 8.0), (17.6, 8.0), blink);
        }
        Glyph::Attention => {
            c.line((23.6, 5.1), (23.6, 7.2), blink);
            c.dot(23.6, 9.1, 0.85, blink);
        }
        Glyph::Offline => {}
    }
    c.0.iter().flat_map(|a| [0, 0, 0, (a * 255.0).round() as u8]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Glyph; 7] =
        [Glyph::Wired, Glyph::Wireless, Glyph::Identifying, Glyph::Opening, Glyph::Dropped, Glyph::Offline, Glyph::Attention];

    #[test]
    fn every_state_is_distinct_without_motion() {
        let images: Vec<Vec<u8>> = ALL.iter().map(|g| still(*g)).collect();
        for (i, a) in images.iter().enumerate() {
            assert_eq!(a.len(), (WIDTH * HEIGHT * 4) as usize);
            for b in &images[i + 1..] {
                let differing = a.iter().zip(b).filter(|(x, y)| x.abs_diff(**y) > 40).count();
                assert!(differing > 20);
            }
        }
    }

    #[test]
    fn blinking_stops_after_the_set_number_of_times() {
        let count = |g| (0..1_000).take_while(|n| frame(g, *n).is_some()).count() as u32;
        assert_eq!(count(Glyph::Dropped), 2 * FRAMES);
        assert_eq!(count(Glyph::Attention), 3 * FRAMES);
        assert_eq!(count(Glyph::Identifying), 1_000);
        assert_eq!(count(Glyph::Wired), 0);
    }
}
