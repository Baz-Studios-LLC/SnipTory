//! Windows frame source for the shared bounded GIF encoder.
use anyhow::{Result, bail};
use image::RgbaImage;
use sniptory::gif_stream::{self, Sample};
pub use sniptory::gif_stream::{Control, RecordedGif};
use std::{
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::*,
    Graphics::{Dwm::DwmFlush, Gdi::*},
    UI::WindowsAndMessaging::*,
};

pub fn start(
    region: RECT,
    root: PathBuf,
    finished: impl FnOnce(Result<Option<RecordedGif>, String>) + Send + 'static,
) -> Result<Control> {
    let width = u32::try_from(region.right - region.left).unwrap_or(0);
    let height = u32::try_from(region.bottom - region.top).unwrap_or(0);
    gif_stream::validate_dimensions(width, height)?;
    let control = Control::default();
    let worker_control = control.clone();
    std::thread::Builder::new()
        .name("sniptory-gif".into())
        .spawn(move || {
            let result =
                gif_stream::record(width, height, root, &worker_control, move |tx, control| {
                    let mut grabber = RegionGrabber::new(region)?;
                    unsafe {
                        let _ = DwmFlush();
                    }
                    let started = Instant::now();
                    let interval = Duration::from_nanos(1_000_000_000 / 12);
                    let mut next = started;
                    while !control.stopping() {
                        let sample = Sample {
                            at: started.elapsed(),
                            pixels: grabber.frame()?,
                        };
                        match tx.try_send(Ok(sample)) {
                            Ok(()) | Err(mpsc::TrySendError::Full(_)) => {}
                            Err(mpsc::TrySendError::Disconnected(_)) => break,
                        }
                        next += interval;
                        let now = Instant::now();
                        if next > now {
                            std::thread::sleep(next - now);
                        } else {
                            next = now;
                        }
                    }
                    control.finish_at(started.elapsed());
                    Ok(())
                });
            finished(result.map_err(|e| format!("{e:#}")));
        })?;
    Ok(control)
}

struct RegionGrabber {
    screen: HDC,
    memory: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u8,
    region: RECT,
}
impl RegionGrabber {
    fn new(region: RECT) -> Result<Self> {
        // SAFETY: the capture thread owns this DC, selected DIB, and its memory.
        unsafe {
            let screen = GetDC(None);
            if screen.is_invalid() {
                bail!("Cannot access the desktop for recording");
            }
            let memory = CreateCompatibleDC(Some(screen));
            if memory.is_invalid() {
                ReleaseDC(None, screen);
                bail!("Cannot create recording DC");
            }
            let mut bits = std::ptr::null_mut();
            let result = CreateDIBSection(
                Some(screen),
                &crate::capture::bitmap_info(
                    region.right - region.left,
                    region.bottom - region.top,
                ),
                DIB_RGB_COLORS,
                &mut bits,
                None,
                0,
            );
            let bitmap = match result {
                Ok(bitmap) => bitmap,
                Err(error) => {
                    let _ = DeleteDC(memory);
                    ReleaseDC(None, screen);
                    return Err(error.into());
                }
            };
            if bits.is_null() {
                let _ = DeleteObject(bitmap.into());
                let _ = DeleteDC(memory);
                ReleaseDC(None, screen);
                bail!("Recording buffer is unavailable");
            }
            let previous = SelectObject(memory, bitmap.into());
            Ok(Self {
                screen,
                memory,
                bitmap,
                previous,
                bits: bits.cast(),
                region,
            })
        }
    }
    fn frame(&mut self) -> Result<RgbaImage> {
        unsafe {
            let width = self.region.right - self.region.left;
            let height = self.region.bottom - self.region.top;
            BitBlt(
                self.memory,
                0,
                0,
                width,
                height,
                Some(self.screen),
                self.region.left,
                self.region.top,
                SRCCOPY | CAPTUREBLT,
            )?;
            let mut cursor = CURSORINFO {
                cbSize: std::mem::size_of::<CURSORINFO>() as u32,
                ..Default::default()
            };
            if GetCursorInfo(&mut cursor).is_ok() && cursor.flags == CURSOR_SHOWING {
                let mut icon = ICONINFO::default();
                if GetIconInfo(HICON(cursor.hCursor.0), &mut icon).is_ok() {
                    let _ = DrawIconEx(
                        self.memory,
                        cursor.ptScreenPos.x - self.region.left - icon.xHotspot as i32,
                        cursor.ptScreenPos.y - self.region.top - icon.yHotspot as i32,
                        HICON(cursor.hCursor.0),
                        0,
                        0,
                        0,
                        None,
                        DI_NORMAL,
                    );
                    if !icon.hbmMask.is_invalid() {
                        let _ = DeleteObject(icon.hbmMask.into());
                    }
                    if !icon.hbmColor.is_invalid() {
                        let _ = DeleteObject(icon.hbmColor.into());
                    }
                }
            }
            let _ = GdiFlush();
            let mut bytes =
                std::slice::from_raw_parts(self.bits, width as usize * height as usize * 4)
                    .to_vec();
            for pixel in bytes.chunks_exact_mut(4) {
                pixel.swap(0, 2);
                pixel[3] = 255;
            }
            Ok(RgbaImage::from_raw(width as u32, height as u32, bytes).unwrap())
        }
    }
}
impl Drop for RegionGrabber {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.memory, self.previous);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.memory);
            ReleaseDC(None, self.screen);
        }
    }
}
