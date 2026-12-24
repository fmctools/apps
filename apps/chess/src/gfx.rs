/// What the screens need from the display: filled rectangles, text and pixel blocks (the watch's `Api` provides all three).
pub trait Gfx {
    fn rect(&self, x: i16, y: i16, w: u16, h: u16, rgb565: u16);
    fn text(&self, x: i16, y: i16, text: &str, rgb565: u16);
    /// Draws `w * h` row-major RGB565 pixels with the top-left at (x, y). One call per board square is much faster than rects.
    fn pixels(&self, px: &[u16], x: i16, y: i16, w: u16, h: u16);
}

pub const fn rgb(r: u32, g: u32, b: u32) -> u16 {
    (((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3)) as u16
}
