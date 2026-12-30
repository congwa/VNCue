//! 菜单栏图标：圆点、连线和显示器。逐帧渲染为模板图片，由系统配色。

use std::time::Duration;
use vncue_core::view::Glyph;

/// 画布 32×22 点，按三倍像素渲染，在普通屏和视网膜屏上都清晰。
pub const POINTS: (usize, usize) = (32, 22);
const SCALE: usize = 3;
pub const WIDTH: u32 = (POINTS.0 * SCALE) as u32;
pub const HEIGHT: u32 = (POINTS.1 * SCALE) as u32;

const STROKE: f32 = 1.6;

/// 一轮动画的帧数和每帧的时长，所有状态都首尾相接、一直循环。
/// 系统每换一帧都要重绘菜单栏，所以动作越慢帧率越低。
fn motion(glyph: Glyph) -> (u32, Duration) {
    let (frames, ms) = match glyph {
        Glyph::Opening => (12, 83),
        Glyph::Identifying => (12, 87),
        Glyph::Dropped | Glyph::Attention => (14, 100),
        Glyph::Wired => (17, 100),
        Glyph::Wireless => (18, 100),
        Glyph::Offline => (16, 200),
        // 光标走一圈的时间里，光点来回两趟、或起伏四次，首尾正好接上。
        Glyph::UsingWired | Glyph::WatchedWired => (32, 100),
        Glyph::UsingWireless | Glyph::WatchedWireless => (36, 100),
    };
    (frames, Duration::from_millis(ms))
}

pub fn frame(glyph: Glyph) -> Duration {
    motion(glyph).1
}

/// 一轮动画的全部画面，循环播放。
pub fn cycle(glyph: Glyph) -> Vec<Vec<u8>> {
    let n = motion(glyph).0;
    (0..n).map(|i| render(glyph, Some(i as f32 / n as f32))).collect()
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

    /// 挖空，露出下面的底色。
    fn cut(&mut self, distance: impl Fn(f32, f32) -> f32) {
        let mut hole = Canvas(vec![0.0; self.0.len()]);
        hole.fill(1.0, distance);
        self.0.iter_mut().zip(hole.0).for_each(|(a, h)| *a *= 1.0 - h);
    }

    /// 亮着的显示器，里面有一个光标。`at` 是光标尖的位置，相对显示器左上角。
    fn lit(&mut self, left: f32, at: (f32, f32)) {
        self.rect((left - STROKE / 2.0, 3.0 - STROKE / 2.0, 10.0 + STROKE, 8.0 + STROKE), 2.2 + STROKE / 2.0, false, 1.0);
        self.line((left + 2.8, 13.6), (left + 7.2, 13.6), 1.0);
        let (x0, y0) = (left + at.0, 3.0 + at.1);
        self.cut(|x, y| polygon(&POINTER, x - x0, y - y0) - 0.25);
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
/// 光标的轮廓，尖在原点。
const POINTER: [(f32, f32); 4] = [(0.0, 0.0), (0.0, 4.7), (1.3, 3.5), (3.3, 3.5)];

/// 到多边形边缘的有符号距离，内部为负。
fn polygon(points: &[(f32, f32)], x: f32, y: f32) -> f32 {
    let (mut best, mut inside) = (f32::MAX, false);
    for (i, a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let t = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
        best = best.min((x - a.0 - t * dx).hypot(y - a.1 - t * dy));
        if (a.1 > y) != (b.1 > y) && x < a.0 + (y - a.1) / dy * dx {
            inside = !inside;
        }
    }
    if inside { -best } else { best }
}

/// 光标依次停在三处，中间平滑移动。
fn roam(t: f32) -> (f32, f32) {
    const STOPS: [(f32, f32); 3] = [(2.3, 0.7), (5.2, 1.9), (3.0, 2.5)];
    let at = t.rem_euclid(1.0) * 3.0;
    let (i, t) = (at as usize % 3, at.fract());
    // 前四成时间停着。
    let t = ((t - 0.4) / 0.6).max(0.0);
    let t = t * t * (3.0 - 2.0 * t);
    let (a, b) = (STOPS[i], STOPS[(i + 1) % 3]);
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

/// 正在使用屏幕共享。左边是这台 Mac，亮着的一端是被控制的一端。
fn render_live(glyph: Glyph, phase: Option<f32>) -> Canvas {
    let mut c = Canvas(vec![0.0; (WIDTH * HEIGHT) as usize]);
    let watched = glyph.is_watched();
    let pointer = roam(phase.unwrap_or(0.0));
    // 被控时左右相反，连线随显示器平移。
    let (screen, dot, line) = if watched { (1.4, 26.2, (12.2, 22.0)) } else { (18.6, 3.8, (8.0, 17.8)) };
    c.lit(screen, pointer);
    c.dot(dot, 8.0, 2.7, 1.0);
    if matches!(glyph, Glyph::UsingWired | Glyph::WatchedWired) {
        c.line((line.0, 8.0), (line.1, 8.0), 1.0);
        let middle = (line.0 + line.1) / 2.0;
        let (x, r) = match phase {
            None => (middle, 2.2),
            // 从对方流向这台。
            Some(t) if watched => {
                let t = (t * 3.0).fract();
                (line.1 - 9.8 * t, 1.0 + 1.2 * (t.min(1.0 - t) / 0.2).min(1.0))
            }
            Some(t) => (middle - 3.5 * (t * 2.0 * std::f32::consts::TAU).cos(), 2.2),
        };
        c.dot(x, 8.0, r, 1.0);
    } else {
        for (i, x) in DOTS.iter().enumerate() {
            let lift = phase.map_or(0.0, |t| 1.8 * ((t * 4.0 - i as f32 * 0.18) * std::f32::consts::TAU).sin());
            c.dot(if watched { 30.0 - x } else { *x }, 8.0 - lift, 1.15, 1.0);
        }
    }
    c
}

fn render(glyph: Glyph, phase: Option<f32>) -> Vec<u8> {
    let c = if glyph.is_live() { render_live(glyph, phase) } else { render_state(glyph, phase) };
    c.0.iter().flat_map(|a| [0, 0, 0, (a * 255.0).round() as u8]).collect()
}

fn render_state(glyph: Glyph, phase: Option<f32>) -> Canvas {
    let mut c = Canvas(vec![0.0; (WIDTH * HEIGHT) as usize]);
    let wave = |t: f32| (t * std::f32::consts::TAU).sin();
    // 离线时整体变淡，动画是缓慢的明暗起伏。
    let base = if glyph == Glyph::Offline { 0.38 + 0.17 * phase.map_or(0.0, wave) } else { 1.0 };
    c.dot(3.8, 8.0, 2.7, base);
    c.rect((18.6, 3.0, 10.0, 8.0), 2.2, true, base);
    c.line((21.4, 13.6), (25.8, 13.6), base);
    let blink = phase.map_or(1.0, |t| 0.56 + 0.44 * (t * std::f32::consts::TAU).cos());
    match glyph {
        Glyph::Wired => {
            c.line((8.0, 8.0), (17.8, 8.0), 1.0);
            // 光点沿着线流向显示器，在两端变小，但始终比线粗。
            if let Some(t) = phase {
                c.dot(8.0 + 9.8 * t, 8.0, 1.0 + 1.2 * (t.min(1.0 - t) / 0.2).min(1.0), 1.0);
            }
        }
        Glyph::Wireless => {
            // 三个点像波浪一样起伏，始终不变淡，与识别中区分开。
            for (i, x) in DOTS.iter().enumerate() {
                let lift = phase.map_or(0.0, |t| 1.8 * wave(t - i as f32 * 0.18));
                c.dot(*x, 8.0 - lift, 1.15, 1.0);
            }
        }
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
        _ => {}
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Glyph; 11] = [
        Glyph::Wired,
        Glyph::Wireless,
        Glyph::Identifying,
        Glyph::Opening,
        Glyph::Dropped,
        Glyph::Offline,
        Glyph::Attention,
        Glyph::UsingWired,
        Glyph::UsingWireless,
        Glyph::WatchedWired,
        Glyph::WatchedWireless,
    ];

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
    fn every_state_keeps_moving() {
        for glyph in ALL {
            let cycle = cycle(glyph);
            let change = |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or_default();
            // 含最后一帧回到第一帧：每一步都有变化，画面不会停住。
            for (i, a) in cycle.iter().enumerate() {
                assert!(*a != cycle[(i + 1) % cycle.len()], "{glyph:?} 第 {i} 帧没有变化");
            }
            // 幅度足够大，在菜单栏里看得出来。
            assert!(cycle.iter().any(|f| change(&cycle[0], f) > 40), "{glyph:?}");
        }
    }
}
