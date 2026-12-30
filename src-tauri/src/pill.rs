//! 被控制时的菜单栏图标：蓝底白字，写着延迟，在深色和浅色菜单栏上都醒目。

use crate::glyph;
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2_app_kit::{
    NSBezierPath, NSColor, NSFont, NSFontAttributeName, NSFontWeightMedium, NSForegroundColorAttributeName, NSImage, NSStringDrawing,
};
use objc2_foundation::{NSAttributedStringKey, NSDictionary, NSPoint, NSRect, NSSize, NSString};

const RADIUS: f64 = 6.0;
const FONT: f64 = 13.0;
/// 图标左边、图标与文字之间、文字右边的留白。
const PAD: (f64, f64, f64) = (3.0, 3.0, 7.0);
/// 按最宽的常见数值留位置，数字变化时宽度不跳。
const WIDEST: &str = "88 ms";

type Style = NSDictionary<NSAttributedStringKey, AnyObject>;

fn style() -> Retained<Style> {
    let font = NSFont::monospacedDigitSystemFontOfSize_weight(FONT, unsafe { NSFontWeightMedium });
    let keys = unsafe { [NSFontAttributeName, NSForegroundColorAttributeName] };
    NSDictionary::from_slices(&keys, &[&**font as &AnyObject, &**NSColor::whiteColor() as &AnyObject])
}

/// `glyph` 是一帧白色的图标。没有测到延迟时 `text` 为空，只有图标。
pub fn image(glyph: Retained<NSImage>, text: &str) -> Retained<NSImage> {
    let (style, text) = (style(), NSString::from_str(text));
    let measure = |s: &NSString| unsafe { s.sizeWithAttributes(Some(&style)) };
    let words = measure(&text);
    let (icon, height) = (glyph::POINTS.0 as f64, glyph::POINTS.1 as f64);
    let room = if text.is_empty() { 0.0 } else { PAD.1 + words.width.max(measure(&NSString::from_str(WIDEST)).width) };
    let right = if text.is_empty() { PAD.0 } else { PAD.2 };
    let size = NSSize::new((PAD.0 + icon + room + right).ceil(), height);
    let draw = RcBlock::new(move |_: NSRect| {
        let all = NSRect::new(NSPoint::ZERO, size);
        NSColor::colorWithSRGBRed_green_blue_alpha(31.0 / 255.0, 111.0 / 255.0, 219.0 / 255.0, 1.0).setFill();
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(all, RADIUS, RADIUS).fill();
        glyph.drawInRect(NSRect::new(NSPoint::new(PAD.0, 0.0), NSSize::new(icon, height)));
        let at = NSPoint::new(PAD.0 + icon + PAD.1, (height - words.height) / 2.0);
        unsafe { text.drawAtPoint_withAttributes(at, Some(&style)) };
        Bool::YES
    });
    NSImage::imageWithSize_flipped_drawingHandler(size, false, &draw)
}
