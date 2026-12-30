//! A top-down premultiplied BGRA DIB, shared by Direct2D and UpdateLayeredWindow.
//! Everything here is created, used and destroyed on the overlay thread.
use windows::{
    core::{w, Error, Interface, Result},
    Win32::{
        Foundation::{COLORREF, HWND, POINT, RECT, SIZE},
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::*,
        },
        UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA},
    },
};

struct Bitmap {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    #[cfg(test)]
    bits: *const u8,
}

impl Bitmap {
    fn new(size: SIZE) -> Result<Self> {
        unsafe {
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: size.cx,
                    biHeight: -size.cy,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let dc = CreateCompatibleDC(None);
            let mut dib = Self {
                dc,
                bitmap,
                old: HGDIOBJ::default(),
                #[cfg(test)]
                bits: bits.cast(),
            };
            if dc.is_invalid() {
                return Err(Error::from_win32());
            }
            dib.old = SelectObject(dc, bitmap);
            if dib.old.is_invalid() {
                return Err(Error::from_win32());
            }
            Ok(dib)
        }
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            if !self.old.is_invalid() {
                SelectObject(self.dc, self.old);
            }
            let _ = DeleteObject(self.bitmap);
            let _ = DeleteDC(self.dc);
        }
    }
}

pub struct Canvas {
    brush: ID2D1SolidColorBrush,
    target: ID2D1DCRenderTarget,
    shapes: ID2D1Factory,
    round: ID2D1StrokeStyle,
    fonts: IDWriteFactory,
    fallback: Option<IDWriteFontFallback>,
    // Drop the render target before deselecting the bitmap.
    dib: Bitmap,
    pub size: SIZE,
    pub scale: f32,
}

fn color(rgb: u32, a: f32) -> D2D1_COLOR_F {
    let channel = |shift: u32| ((rgb >> shift) & 255) as f32 / 255.;
    D2D1_COLOR_F { r: channel(16), g: channel(8), b: channel(0), a }
}

pub fn rect(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }
}

#[derive(Clone, Copy)]
pub struct Font(pub f32, pub i32); // size, weight

pub struct Text {
    layout: IDWriteTextLayout,
    pub width: f32,
    pub height: f32,
}

/// Chinese that suits the typeface, where it is installed. Windows picks everything else.
fn fallback(fonts: &IDWriteFactory) -> Result<IDWriteFontFallback> {
    const HAN: [DWRITE_UNICODE_RANGE; 4] = [
        DWRITE_UNICODE_RANGE { first: 0x2e80, last: 0x9fff },
        DWRITE_UNICODE_RANGE { first: 0xf900, last: 0xfaff },
        DWRITE_UNICODE_RANGE { first: 0xff00, last: 0xffef },
        DWRITE_UNICODE_RANGE { first: 0x20000, last: 0x323af },
    ];
    let families = [w!("Noto Serif SC").as_ptr(), w!("Microsoft YaHei UI").as_ptr()];
    unsafe {
        let factory: IDWriteFactory2 = fonts.cast()?;
        let builder = factory.CreateFontFallbackBuilder()?;
        builder.AddMapping(&HAN, &families, None, None, None, 1.)?;
        builder.AddMappings(&factory.GetSystemFontFallback()?)?;
        builder.CreateFontFallback()
    }
}

impl Canvas {
    pub fn new(size: SIZE, scale: f32) -> Result<Self> {
        let dib = Bitmap::new(size)?;
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let fonts: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let fallback = fallback(&fonts).ok();
            let target = factory.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: scale * 96.,
                dpiY: scale * 96.,
                ..Default::default()
            })?;
            target.BindDC(dib.dc, &RECT { left: 0, top: 0, right: size.cx, bottom: size.cy })?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = target.CreateSolidColorBrush(&color(0, 1.), None)?;
            let round = factory.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    miterLimit: 10.,
                    ..Default::default()
                },
                None,
            )?;
            Ok(Self { target, brush, shapes: factory, round, fonts, fallback, dib, size, scale })
        }
    }

    pub fn present(&self, hwnd: HWND, origin: POINT) -> Result<()> {
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
            BlendFlags: 0,
        };
        unsafe {
            UpdateLayeredWindow(
                hwnd,
                None,
                Some(&origin),
                Some(&self.size),
                self.dib.dc,
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        }
    }

    #[cfg(test)]
    pub fn pixels(&self) -> &[u8] {
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts(self.dib.bits, (self.size.cx * self.size.cy * 4) as usize)
        }
    }

    pub fn frame(&self, draw: impl FnOnce() -> Result<()>) -> Result<()> {
        unsafe {
            self.target.BeginDraw();
            self.target.Clear(Some(&color(0, 0.)));
            let result = draw();
            self.target.EndDraw(None, None)?;
            result
        }
    }

    pub fn fill(&self, r: D2D_RECT_F, radius: f32, rgb: u32, alpha: f32) {
        unsafe {
            self.brush.SetColor(&color(rgb, alpha));
            self.target.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius },
                &self.brush,
            );
        }
    }

    pub fn line(&self, a: (f32, f32), b: (f32, f32), rgb: u32, width: f32) {
        unsafe {
            self.brush.SetColor(&color(rgb, 1.));
            self.target.DrawLine(
                D2D_POINT_2F { x: a.0, y: a.1 },
                D2D_POINT_2F { x: b.0, y: b.1 },
                &self.brush,
                width,
                &self.round,
            );
        }
    }

    /// A circle around `c`. `r` is the middle of the stroke.
    pub fn ring(&self, c: (f32, f32), r: f32, rgb: u32, width: f32) {
        let center = D2D_POINT_2F { x: c.0, y: c.1 };
        unsafe {
            self.brush.SetColor(&color(rgb, 1.));
            self.target.DrawEllipse(
                &D2D1_ELLIPSE { point: center, radiusX: r, radiusY: r },
                &self.brush,
                width,
                None,
            );
        }
    }

    /// A quarter of that circle, clockwise from `turn` (0 = top, 1 = once around).
    pub fn quarter(&self, c: (f32, f32), r: f32, turn: f32, rgb: u32, width: f32) -> Result<()> {
        let at = |turn: f32| {
            let (sin, cos) = (turn * std::f32::consts::TAU).sin_cos();
            D2D_POINT_2F { x: c.0 + r * sin, y: c.1 - r * cos }
        };
        unsafe {
            let path = self.shapes.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.BeginFigure(at(turn), D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: at(turn + 0.25),
                size: D2D_SIZE_F { width: r, height: r },
                rotationAngle: 0.,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
            self.brush.SetColor(&color(rgb, 1.));
            self.target.DrawGeometry(&path, &self.brush, width, &self.round);
        }
        Ok(())
    }

    // None = keep all shaped lines for bottom clipping. A line limit uses
    // DirectWrite trimming, including its fallback-aware ellipsis object.
    pub fn layout(&self, value: &str, font: Font, width: f32, line: f32, lines: Option<u32>) -> Result<Text> {
        unsafe {
            let format = self.fonts.CreateTextFormat(
                w!("Palatino Linotype"),
                None,
                DWRITE_FONT_WEIGHT(font.1),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                font.0,
                w!("en-us"),
            )?;
            if let Some(fallback) = &self.fallback {
                format.cast::<IDWriteTextFormat1>()?.SetFontFallback(fallback)?;
            }
            format.SetWordWrapping(if lines == Some(1) {
                DWRITE_WORD_WRAPPING_NO_WRAP
            } else {
                DWRITE_WORD_WRAPPING_EMERGENCY_BREAK
            })?;
            format.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, line, line * 0.5 + font.0 * 0.36)?;
            if lines.is_some() {
                let sign = self.fonts.CreateEllipsisTrimmingSign(&format)?;
                format.SetTrimming(
                    &DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        ..Default::default()
                    },
                    &sign,
                )?;
            }
            let units: Vec<_> = value.encode_utf16().collect();
            let layout = self.fonts.CreateTextLayout(
                &units,
                &format,
                width,
                lines.map_or(65536., |n| n as f32 * line),
            )?;
            let mut metrics = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut metrics)?;
            Ok(Text {
                layout,
                width: metrics.width.ceil().min(width),
                height: metrics.height,
            })
        }
    }

    pub fn text(&self, text: &Text, x: f32, y: f32, rgb: u32) {
        unsafe {
            self.brush.SetColor(&color(rgb, 1.));
            self.target.DrawTextLayout(
                D2D_POINT_2F { x, y },
                &text.layout,
                &self.brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
        }
    }

    /// The newest lines: what does not fit is cut off at the top.
    pub fn caption(&self, text: &Text, area: D2D_RECT_F, rgb: u32) {
        unsafe {
            self.target.PushAxisAlignedClip(&area, D2D1_ANTIALIAS_MODE_ALIASED);
            self.text(text, area.left, area.top.min(area.bottom - text.height), rgb);
            self.target.PopAxisAlignedClip();
        }
    }
}
