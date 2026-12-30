//! 把卡片画出来。须在向下为正的绘图环境里调用。

use super::card::{BUTTON, CX, Card, DOT, Phase, clamp, ease, mix, row};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{
    NSAffineTransformNSAppKitAdditions, NSBezierPath, NSColor, NSCompositingOperation, NSFont, NSFontAttributeName, NSFontWeightMedium,
    NSFontWeightRegular, NSFontWeightSemibold, NSForegroundColorAttributeName, NSGraphicsContext, NSImage, NSLineBreakMode, NSLineCapStyle,
    NSLineJoinStyle, NSMutableParagraphStyle, NSParagraphStyleAttributeName, NSShadow, NSStringDrawing, NSTextAlignment,
};
use objc2_foundation::{NSAffineTransform, NSDictionary, NSPoint, NSRect, NSSize, NSString};
use std::f64::consts::PI;
use vncue_core::parcel::Ready;

pub struct Theme {
    card: u32,
    text: u32,
    muted: u32,
    track: u32,
    pub green: u32,
    pub orange: u32,
    /// 按钮底色和阴影的不透明度。
    button: (u32, f64),
    shadow: f64,
}

pub const DARK: Theme = Theme {
    card: 0x2d2d30,
    text: 0xf5f5f7,
    muted: 0xababb2,
    track: 0x56565c,
    green: 0x3ccb72,
    orange: 0xff9f45,
    button: (0xffffff, 0.12),
    shadow: 0.45,
};
pub const LIGHT: Theme = Theme {
    card: 0xf9f9fb,
    text: 0x1d1d1f,
    muted: 0x63636a,
    track: 0xc9c9ce,
    green: 0x1f9d4d,
    orange: 0xc25a00,
    button: (0x000000, 0.06),
    shadow: 0.2,
};

pub fn color(hex: u32, alpha: f64) -> Retained<NSColor> {
    let part = |shift: u32| f64::from(hex >> shift & 0xff) / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(part(16), part(8), part(0), alpha)
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

/// 一组向右下平移过的图形，坐标沿用设计稿里 280×44 的画布。
struct Pen {
    alpha: f64,
}

const ORIGIN: (f64, f64) = (DOT.0 - 14.0, DOT.1 - 22.0);

impl Pen {
    fn dot(&self, x: f64, r: f64, hex: u32, alpha: f64) {
        color(hex, alpha * self.alpha).setFill();
        NSBezierPath::bezierPathWithOvalInRect(rect(ORIGIN.0 + x - r, DOT.1 - r, r * 2.0, r * 2.0)).fill();
    }

    fn stroke(&self, path: &NSBezierPath, width: f64, hex: u32, alpha: f64) {
        color(hex, alpha * self.alpha).setStroke();
        path.setLineWidth(width);
        path.setLineCapStyle(NSLineCapStyle::Round);
        path.setLineJoinStyle(NSLineJoinStyle::Round);
        path.stroke();
    }

    fn line(&self, points: &[(f64, f64)], width: f64, hex: u32) {
        let path = NSBezierPath::bezierPath();
        for (i, (x, y)) in points.iter().enumerate() {
            let at = NSPoint::new(ORIGIN.0 + x, ORIGIN.1 + y);
            if i == 0 { path.moveToPoint(at) } else { path.lineToPoint(at) }
        }
        self.stroke(&path, width, hex, 1.0);
    }

    fn text(&self, text: &str, at: NSRect, font: &NSFont, hex: u32, align: NSTextAlignment) {
        let style = NSMutableParagraphStyle::new();
        style.setAlignment(align);
        style.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
        let ink = color(hex, self.alpha);
        let keys = unsafe { [NSFontAttributeName, NSForegroundColorAttributeName, NSParagraphStyleAttributeName] };
        let values: [&AnyObject; 3] = [font.as_ref(), ink.as_ref(), style.as_ref()];
        let attributes = NSDictionary::from_slices(&keys, &values);
        unsafe { NSString::from_str(text).drawInRect_withAttributes(at, Some(&attributes)) };
    }
}

/// 水滴、颈部和卡片是同一条轮廓，颈部收到零就断开。
fn blob(c: &Card) -> Option<Retained<NSBezierPath>> {
    let o = c.open.at;
    if o < 0.015 {
        return None;
    }
    let (more, sq, over) = ((o - 1.0).max(0.0), c.squash.at, c.over.at);
    let w = mix(14.0, 160.0, ease((o - 0.22) / 0.78)) + more * 130.0 + over * 6.0 + sq * 12.0;
    let h = mix(0.0, c.tall.at, ease(o / 0.85)) + more * 90.0 + over * 5.0 - sq * 10.0;
    let (y0, r) = (-1.0, 24f64.min(w).min(h / 2.0).max(0.0));
    let y1 = y0 + 13.0 * clamp(o);
    let n = clamp(c.neck.at);
    let a = (mix(20.0, 13.0, clamp(o)) * n).min(w);
    // 卡片从图标正下方长出来，靠近屏幕边缘时边长边挪到放得下的位置。
    let mid = mix(c.icon_x, CX, ease((o - 0.22) / 0.78));
    let (l, right, b, m) = (mid - w, mid + w, y1 + h, (y0 + y1) / 2.0);
    // 水滴还没有颈部宽时，上沿不留圆角，免得和颈部断开。
    let top = if a >= 1.0 { r.min((w - a - (c.icon_x - mid).abs()).max(0.0)) } else { r };
    let f = 11f64.min(w - r - a - (c.icon_x - mid).abs()).max(0.0) * n;
    let x = c.icon_x;

    let path = NSBezierPath::bezierPath();
    let mut at = (0.0, 0.0);
    let mut go = |x: f64, y: f64, via: Option<(f64, f64)>| {
        let end = NSPoint::new(x, y);
        match via {
            None => path.lineToPoint(end),
            Some(q) => path.curveToPoint_controlPoint1_controlPoint2(
                end,
                NSPoint::new(mix(at.0, q.0, 2.0 / 3.0), mix(at.1, q.1, 2.0 / 3.0)),
                NSPoint::new(mix(x, q.0, 2.0 / 3.0), mix(y, q.1, 2.0 / 3.0)),
            ),
        }
        at = (x, y);
    };
    let neck = a >= 1.0;
    path.moveToPoint(if neck { NSPoint::new(x - a - 9.0, y0) } else { NSPoint::new(l + r, y1) });
    if neck {
        go(x + a + 9.0, y0, None);
        go(x + a, m, Some((x + a, y0)));
        go(x + a + f, y1, Some((x + a, y1)));
    }
    go(right - top, y1, None);
    go(right, y1 + top, Some((right, y1)));
    go(right, b - r, None);
    go(right - r, b, Some((right, b)));
    go(l + r, b, None);
    go(l, b - r, Some((l, b)));
    go(l, y1 + top, None);
    go(l + top, y1, Some((l, y1)));
    if neck {
        go(x - a - f, y1, None);
        go(x - a, m, Some((x - a, y1)));
        go(x - a - 9.0, y0, Some((x - a, y0)));
    }
    path.closePath();
    Some(path)
}

/// 阴影的偏移以屏幕为准，不随绘图环境翻转，所以向下是负数。
fn shadow(theme: &Theme) {
    let shadow = NSShadow::new();
    shadow.setShadowColor(Some(&color(0, theme.shadow)));
    shadow.setShadowOffset(NSSize::new(0.0, -10.0));
    shadow.setShadowBlurRadius(24.0);
    shadow.set();
}

pub fn paint(c: &Card, theme: &Theme, icon: Option<&NSImage>) {
    let Some(blob) = blob(c) else { return ghost(c, icon) };
    NSGraphicsContext::saveGraphicsState_class();
    shadow(theme);
    color(theme.card, 1.0).setFill();
    blob.fill();
    NSGraphicsContext::restoreGraphicsState_class();
    let alpha = clamp((c.open.at - 0.9) / 0.09);
    if alpha > 0.0 {
        NSGraphicsContext::saveGraphicsState_class();
        let scale = mix(0.94, 1.0, clamp(c.open.at)) + c.over.at * 0.02;
        let zoom = NSAffineTransform::transform();
        zoom.translateXBy_yBy(CX, 12.0);
        zoom.scaleBy(scale);
        zoom.translateXBy_yBy(-CX, -12.0);
        zoom.concat();
        content(c, theme, &Pen { alpha });
        NSGraphicsContext::restoreGraphicsState_class();
    }
    ghost(c, icon);
}

/// 配对了几台时，每台一行：圆点、名称、线路。
fn rows(c: &Card, theme: &Theme, pen: &Pen) {
    let aimed = c.aimed();
    let (medium, regular) = unsafe { (NSFontWeightMedium, NSFontWeightRegular) };
    let (name, note) = (NSFont::systemFontOfSize_weight(15.0, medium), NSFont::systemFontOfSize_weight(13.0, regular));
    for (i, t) in c.rows().iter().enumerate() {
        let [l, top, r, b] = row(i);
        let (on, ready) = (aimed == Some(i), t.ready == Ready::Yes);
        if on {
            color(theme.green, 0.22 * pen.alpha).setFill();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect(l, top, r - l, b - top), 14.0, 14.0).fill();
        }
        let middle = (top + b) / 2.0;
        let radius = if on { 7.0 } else { 5.0 };
        color(if on { theme.green } else { theme.text }, pen.alpha * if ready { 1.0 } else { 0.35 }).setFill();
        NSBezierPath::bezierPathWithOvalInRect(rect(l + 20.0 - radius, middle - radius, radius * 2.0, radius * 2.0)).fill();
        pen.text(
            &t.name,
            rect(l + 40.0, middle - 10.0, 150.0, 20.0),
            &name,
            if ready { theme.text } else { theme.muted },
            NSTextAlignment::Left,
        );
        pen.text(c.note(t), rect(l + 190.0, middle - 9.0, r - l - 204.0, 19.0), &note, theme.muted, NSTextAlignment::Right);
    }
}

fn content(c: &Card, theme: &Theme, pen: &Pen) {
    if !c.rows().is_empty() {
        return rows(c, theme, pen);
    }
    let (over, done, fail, dim) = (c.aimed().is_some(), c.is_done(), c.phase == Phase::Fail, c.dim());
    let dot = if dim {
        theme.muted
    } else if c.waiting && !over {
        theme.text
    } else {
        theme.green
    };
    pen.dot(14.0, 10.0 + c.over.at * 3.0 + c.squash.at.max(0.0) * 7.0, dot, 1.0);
    if let Some(t) = c.ring.filter(|t| *t < 0.6) {
        let k = 1.0 - (1.0 - t / 0.6).powi(2);
        let r = 11.0 * mix(0.5, 3.2, k);
        let path = NSBezierPath::bezierPathWithOvalInRect(rect(DOT.0 - r, DOT.1 - r, r * 2.0, r * 2.0));
        pen.stroke(&path, 2.0, theme.green, mix(0.9, 0.0, k));
    }
    if c.waiting {
        for i in 0..8 {
            let t = (c.clock / 0.9 - f64::from(i) * 0.1).rem_euclid(1.0);
            let wave = if t < 0.25 { t / 0.25 } else { clamp((0.7 - t) / 0.45) };
            pen.dot(
                40.0 + f64::from(i) * 24.5,
                3.0,
                theme.muted,
                if over {
                    mix(0.25, 1.0, wave)
                } else if dim {
                    0.3
                } else {
                    0.55
                },
            );
        }
    } else {
        let (end, run) = (mix(38.0, 212.0, c.progress), (c.clock * 0.9).rem_euclid(1.0));
        pen.line(&[(38.0, 22.0), (212.0, 22.0)], 6.0, theme.track);
        if c.progress > 0.005 {
            pen.line(&[(38.0, 22.0), (end, 22.0)], 6.0, if fail { theme.orange } else { theme.green });
        }
        if c.phase == Phase::Send && c.progress > 0.06 {
            pen.dot(mix(38.0, end, run), 2.4, 0xffffff, (run * PI).sin());
        }
    }
    let screen = if done {
        theme.green
    } else if fail {
        theme.orange
    } else if dim {
        theme.muted
    } else {
        theme.text
    };
    let frame = rect(ORIGIN.0 + 230.0, ORIGIN.1 + 4.0, 46.0, 31.0);
    pen.stroke(&NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(frame, 7.0, 7.0), 4.0, screen, 1.0);
    pen.line(&[(244.0, 42.0), (262.0, 42.0)], 4.0, screen);
    if done {
        let k = if c.phase == Phase::Done { clamp((c.t - 0.05) / 0.35) } else { 1.0 };
        let (first, second) = (clamp(k / 0.34), clamp((k - 0.34) / 0.66));
        let mut check = vec![(245.0, 20.0), (245.0 + 6.0 * first, 20.0 + 6.0 * first)];
        if second > 0.0 {
            check.push((251.0 + 11.0 * second, 26.0 - 12.0 * second));
        }
        if k > 0.0 {
            pen.line(&check, 4.0, theme.green);
        }
    }
    if fail {
        pen.line(&[(253.0, 12.0), (253.0, 20.0)], 4.0, theme.orange);
        pen.line(&[(253.0, 27.0), (253.0, 27.1)], 4.0, theme.orange);
    }
    let (title, sub) = c.text();
    let width = if c.action().is_some() { 202.0 } else { 280.0 };
    let (semibold, medium, regular) = unsafe { (NSFontWeightSemibold, NSFontWeightMedium, NSFontWeightRegular) };
    let (left, center) = (NSTextAlignment::Left, NSTextAlignment::Center);
    pen.text(&title, rect(68.0, 90.0, width, 20.0), &NSFont::systemFontOfSize_weight(15.0, semibold), theme.text, left);
    let digits = NSFont::monospacedDigitSystemFontOfSize_weight(13.0, regular);
    pen.text(&sub, rect(68.0, 111.0, width, 19.0), &digits, theme.muted, left);
    if let Some(action) = c.action() {
        let [l, t, r, b] = BUTTON;
        color(theme.button.0, theme.button.1 * pen.alpha).setFill();
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect(l, t, r - l, b - t), 16.0, 16.0).fill();
        let font = NSFont::systemFontOfSize_weight(13.0, medium);
        pen.text(action, rect(l, t + 7.0, r - l, 19.0), &font, theme.text, center);
    }
}

fn ghost(c: &Card, icon: Option<&NSImage>) {
    let (Some(g), Some(icon)) = (&c.ghost, icon) else { return };
    let size = 64.0 * g.scale;
    let at = rect(g.at.0 - size / 2.0, g.at.1 - size / 2.0, size, size);
    let whole = NSRect::ZERO;
    unsafe {
        icon.drawInRect_fromRect_operation_fraction_respectFlipped_hints(at, whole, NSCompositingOperation::SourceOver, 0.94, true, None);
    }
}

/// 菜单栏图标里的连线。`frame` 是图标画布在按钮里的位置，线的坐标与 `glyph.rs` 一致。
pub fn icon_line(c: &Card, theme: &Theme, frame: NSRect) {
    let done = c.fraction();
    let (hex, end) = match c.phase {
        Phase::Send if done > 0.02 => (theme.green, done),
        Phase::Fail => (theme.orange, done.max(0.2)),
        Phase::Done => (theme.green, 1.0),
        _ => return,
    };
    let scale = frame.size.height / 22.0;
    // 正在被控制时图标换成带文字的，左右也相反，不在上面画进度。
    if frame.size.width > 33.0 * scale {
        return;
    }
    let y = frame.origin.y + frame.size.height / 2.0;
    let path = NSBezierPath::bezierPath();
    path.moveToPoint(NSPoint::new(frame.origin.x + 9.0 * scale, y));
    path.lineToPoint(NSPoint::new(frame.origin.x + (9.0 + 9.8 * end) * scale, y));
    // 盖住下面原来的线，略粗一点才不露白边。
    Pen { alpha: 1.0 }.stroke(&path, 2.2 * scale, hex, 1.0);
}

#[cfg(test)]
mod tests {
    use super::super::card::tests::{at, caught, reached, run, target};
    use super::super::card::{Card, PANEL};
    use super::*;
    use crate::courier::{Stage, Status};
    use block2::RcBlock;
    use objc2::AnyThread;
    use objc2::runtime::Bool;
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep};
    use vncue_core::parcel::{Refusal, Trouble};
    use vncue_core::text::Lang;

    /// 各个状态都画一遍。设了 `VNCUE_CARD_SHOTS` 时存成图片，供人查看。
    #[test]
    fn every_state_can_be_drawn() {
        let one = || vec![target("Mac mini", Ready::Yes)];
        let grown = |targets, seconds: f64, x: f64| {
            let mut c = reached(targets);
            c.icon_x = x;
            run(&mut c, seconds, true);
            c
        };
        let over = || {
            let mut c = grown(one(), 0.6, CX);
            c.reach(&["一个名字特别长的文件，用来看看省略号会出现在什么地方才合适.pdf".into()]);
            c.point((240.0, 90.0));
            run(&mut c, 0.3, true);
            c
        };
        let many = |on: bool| {
            let all = vec![target("Mac mini", Ready::Yes), target("客厅的 Mac Studio", Ready::Yes), target("旧笔记本", Ready::Offline)];
            let mut c = grown(all, 0.8, CX);
            if on {
                c.point((200.0, 90.0));
                run(&mut c, 0.1, true);
            }
            c
        };
        let told = |stage: Stage, sent: u64, seconds: f64| {
            let mut c = caught();
            run(&mut c, 1.2, false);
            c.hear(at(stage, sent));
            run(&mut c, seconds, false);
            c
        };
        let english = |stage: Option<Stage>| {
            let mut c = stage.map_or_else(|| grown(one(), 0.8, CX), |s| told(s, 46, 1.0));
            c.aim(Lang::En, one());
            c
        };
        let just = |seconds: f64| {
            let mut c = caught();
            run(&mut c, seconds, false);
            c
        };
        let unpaired = || {
            let mut c = grown(vec![], 0.6, CX);
            c.hold(true);
            c.catch();
            run(&mut c, 2.0, false);
            c
        };
        let queued = || {
            let mut c = told(Stage::Sending, 42, 1.0);
            c.hear(at(Stage::Sending, 42).map(|s| Status { queued: 1, ..s }));
            c
        };
        let full = Trouble::Refused(Refusal::Space);
        let shots: Vec<(Card, &Theme)> = vec![
            (grown(one(), 0.08, CX), &DARK),
            (grown(one(), 0.16, CX), &DARK),
            (grown(one(), 0.8, 300.0), &DARK),
            (over(), &DARK),
            (just(0.2), &DARK),
            (just(0.5), &DARK),
            (told(Stage::Sending, 46, 1.0), &DARK),
            (told(Stage::Asking, 0, 1.0), &DARK),
            (told(Stage::Paused, 46, 1.0), &DARK),
            (told(Stage::Done, 100, 1.0), &DARK),
            (told(Stage::Failed(Trouble::Offline), 46, 1.0), &DARK),
            (told(Stage::Failed(full.clone()), 0, 1.0), &DARK),
            (many(false), &DARK),
            (many(true), &DARK),
            (grown(vec![], 0.8, CX), &DARK),
            (unpaired(), &DARK),
            (unpaired(), &LIGHT),
            (queued(), &DARK),
            (grown(vec![target("Mac mini", Ready::Off)], 0.8, CX), &DARK),
            (many(true), &LIGHT),
            (told(Stage::Sending, 46, 1.0), &LIGHT),
            (english(None), &LIGHT),
            (english(Some(Stage::Failed(full))), &LIGHT),
            (english(Some(Stage::Paused)), &LIGHT),
        ];
        let columns = 3;
        let (w, h) = (PANEL.0, 220.0);
        let sheet = NSSize::new(w * columns as f64, h * shots.len().div_ceil(columns) as f64);
        let icon = NSImage::initWithSize(NSImage::alloc(), NSSize::new(1.0, 1.0));
        let draw = RcBlock::new(move |_: NSRect| {
            for (i, (card, theme)) in shots.iter().enumerate() {
                NSGraphicsContext::saveGraphicsState_class();
                let place = NSAffineTransform::transform();
                place.translateXBy_yBy((i % columns) as f64 * w, (i / columns) as f64 * h);
                place.concat();
                color(if std::ptr::eq(*theme, &LIGHT) { 0xdcdce1 } else { 0x44546a }, 1.0).setFill();
                NSBezierPath::bezierPathWithRect(rect(0.0, 0.0, w, h)).fill();
                NSBezierPath::clipRect(rect(0.0, 0.0, w, h));
                paint(card, theme, Some(&icon));
                NSGraphicsContext::restoreGraphicsState_class();
            }
            Bool::YES
        });
        let image = NSImage::imageWithSize_flipped_drawingHandler(sheet, true, &draw);
        let bitmap = NSBitmapImageRep::imageRepWithData(&image.TIFFRepresentation().unwrap()).unwrap();
        let png = unsafe { bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }.unwrap();
        assert!(png.len() > 10_000);
        if let Some(dir) = std::env::var_os("VNCUE_CARD_SHOTS") {
            std::fs::write(std::path::Path::new(&dir).join("cards.png"), png.to_vec()).unwrap();
        }
    }
}
