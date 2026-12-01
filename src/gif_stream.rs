//! Stream captures into a GIF with a single queued frame. Recording length never
//! determines RAM use; slow encoders drop intermediate samples, preserving time.
use anyhow::{Context, Result, bail};
use image::RgbaImage;
use std::{
    fs,
    io::{BufWriter, Write},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU8, AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
#[derive(Clone)]
pub struct Control(Arc<Signals>);
struct Signals {
    mode: AtomicU8,
    end_ms: AtomicU64,
}
impl Default for Control {
    fn default() -> Self {
        Self(Arc::new(Signals {
            mode: AtomicU8::new(0),
            end_ms: AtomicU64::new(0),
        }))
    }
}
impl Control {
    pub fn finish_at(&self, elapsed: Duration) {
        self.0
            .end_ms
            .store(elapsed.as_millis() as u64, Ordering::SeqCst);
    }
    pub fn stop(&self) {
        let _ = self
            .0
            .mode
            .compare_exchange(0, 1, Ordering::SeqCst, Ordering::SeqCst);
    }
    pub fn cancel(&self) {
        self.0.mode.store(2, Ordering::SeqCst);
    }
    pub fn stopping(&self) -> bool {
        self.0.mode.load(Ordering::SeqCst) != 0
    }
    pub fn cancelled(&self) -> bool {
        self.0.mode.load(Ordering::SeqCst) == 2
    }
}
pub use crate::media::RecordedGif;
pub struct Sample {
    pub pixels: RgbaImage,
    pub at: Duration,
}

pub fn validate_dimensions(width: u32, height: u32) -> Result<()> {
    if width == 0
        || height == 0
        || width > u16::MAX as u32
        || height > u16::MAX as u32
        || u64::from(width) * u64::from(height) * 4 > 64 * 1024 * 1024
    {
        bail!("Choose a smaller GIF region (maximum 64 MiB per raw frame).");
    }
    Ok(())
}

/// The producer must honor cancellation. Only one raw frame can wait for encoding.
pub fn record(
    width: u32,
    height: u32,
    root: PathBuf,
    control: &Control,
    producer: impl FnOnce(mpsc::SyncSender<Result<Sample, String>>, Control) -> Result<()>
    + Send
    + 'static,
) -> Result<Option<RecordedGif>> {
    validate_dimensions(width, height)?;
    let folder = root.join("gifs");
    fs::create_dir_all(&folder)?;
    let id = format!(
        "{}-{}",
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos(),
        std::process::id()
    );
    let path = folder.join(format!("{id}.gif"));
    let temporary = path.with_extension("gif.tmp");
    let (tx, rx) = mpsc::sync_channel(1);
    let capture_control = control.clone();
    let capture = std::thread::Builder::new()
        .name("sniptory-gif-capture".into())
        .spawn(move || {
            let result = producer(tx.clone(), capture_control);
            if let Err(error) = result {
                let _ = tx.send(Err(format!("{error:#}")));
            }
        })?;
    let result = encode(&temporary, width, height, rx, control);
    if result.is_err() {
        control.cancel();
    }
    if capture.join().is_err() {
        let _ = fs::remove_file(&temporary);
        bail!("Recording capture worker stopped unexpectedly");
    }
    match result {
        Ok(Some((preview, duration_ms))) if !control.cancelled() => {
            if let Err(error) = fs::rename(&temporary, &path) {
                let _ = fs::remove_file(&temporary);
                return Err(error.into());
            }
            Ok(Some(RecordedGif {
                path,
                preview,
                width,
                height,
                duration_ms,
            }))
        }
        Ok(_) => {
            let _ = fs::remove_file(&temporary);
            Ok(None)
        }
        Err(error) => {
            let _ = fs::remove_file(&temporary);
            Err(error)
        }
    }
}

fn encode(
    path: &std::path::Path,
    width: u32,
    height: u32,
    rx: mpsc::Receiver<Result<Sample, String>>,
    control: &Control,
) -> Result<Option<(RgbaImage, u64)>> {
    let first = match rx.recv() {
        Ok(Ok(first)) => first,
        Ok(Err(error)) => bail!(error),
        Err(_) if control.cancelled() => return Ok(None),
        Err(_) => bail!("Recording stopped before its first frame."),
    };
    anyhow::ensure!(
        first.pixels.dimensions() == (width, height),
        "Recording frame dimensions changed"
    );
    let preview = crate::thumbnail::create(&first.pixels);
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    let mut encoder = gif::Encoder::new(BufWriter::new(file), width as u16, height as u16, &[])?;
    encoder.set_repeat(gif::Repeat::Infinite)?;
    let mut pending = first;
    for incoming in rx {
        if control.cancelled() {
            return Ok(None);
        }
        let next = incoming.map_err(anyhow::Error::msg)?;
        anyhow::ensure!(
            next.pixels.dimensions() == (width, height),
            "Recording frame dimensions changed"
        );
        anyhow::ensure!(next.at >= pending.at, "Recording timestamps went backwards");
        write_sample(&mut encoder, &mut pending, next.at)?;
        pending = next;
    }
    if control.cancelled() {
        return Ok(None);
    }
    let duration_ms = control
        .0
        .end_ms
        .load(Ordering::SeqCst)
        .max(pending.at.as_millis() as u64 + 10);
    write_sample(
        &mut encoder,
        &mut pending,
        Duration::from_millis(duration_ms),
    )?;
    let mut writer = encoder.into_inner()?;
    writer.flush()?;
    writer.into_inner()?.sync_all()?;
    Ok(Some((preview, duration_ms)))
}

fn write_sample<W: Write>(
    encoder: &mut gif::Encoder<W>,
    sample: &mut Sample,
    end: Duration,
) -> Result<()> {
    let mut frame = gif::Frame::from_rgba_speed(
        sample.pixels.width() as u16,
        sample.pixels.height() as u16,
        sample.pixels.as_mut(),
        10,
    );
    frame.dispose = gif::DisposalMethod::Keep;
    let mut delay = ((end.as_millis() + 5) / 10)
        .saturating_sub((sample.at.as_millis() + 5) / 10)
        .max(1);
    while delay > 0 {
        frame.delay = delay.min(u16::MAX as u128) as u16;
        encoder.write_frame(&frame).context("encode GIF frame")?;
        delay -= frame.delay as u128;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancelled_and_failed_recordings_leave_no_partial_files() -> Result<()> {
        let root = std::env::temp_dir().join(format!(
            "sniptory-gif-lifecycle-{}",
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        ));
        let cancelled = record(2, 2, root.clone(), &Control::default(), |tx, control| {
            tx.send(Ok(Sample {
                pixels: RgbaImage::new(2, 2),
                at: Duration::ZERO,
            }))?;
            control.cancel();
            Ok(())
        })?;
        assert!(cancelled.is_none());
        let failed = record(2, 2, root.clone(), &Control::default(), |tx, _| {
            tx.send(Ok(Sample {
                pixels: RgbaImage::new(2, 2),
                at: Duration::ZERO,
            }))?;
            bail!("capture disconnected")
        });
        assert!(failed.is_err());
        assert_eq!(fs::read_dir(root.join("gifs"))?.count(), 0);
        fs::remove_dir_all(root)?;
        Ok(())
    }
    #[test]
    fn rejects_oversized_or_empty_frames() {
        for (w, h) in [(0, 10), (10, 0), (65536, 1), (4097, 4096)] {
            assert!(validate_dimensions(w, h).is_err());
        }
        assert!(validate_dimensions(4096, 4096).is_ok());
    }
    #[test]
    fn streaming_gif_preserves_frames_and_elapsed_time() -> Result<()> {
        let path = std::env::temp_dir().join(format!(
            "sniptory-gif-test-{}.gif",
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        ));
        let control = Control(Arc::new(Signals {
            mode: AtomicU8::new(1),
            end_ms: AtomicU64::new(300),
        }));
        let (tx, rx) = mpsc::channel();
        tx.send(Ok(Sample {
            pixels: RgbaImage::from_pixel(32, 16, image::Rgba([255, 0, 0, 255])),
            at: Duration::ZERO,
        }))?;
        tx.send(Ok(Sample {
            pixels: RgbaImage::from_pixel(32, 16, image::Rgba([0, 0, 255, 255])),
            at: Duration::from_millis(100),
        }))?;
        drop(tx);
        assert_eq!(encode(&path, 32, 16, rx, &control)?.unwrap().1, 300);
        let mut options = gif::DecodeOptions::new();
        options.set_color_output(gif::ColorOutput::RGBA);
        let mut decoder = options.read_info(fs::File::open(&path)?)?;
        let first = decoder.read_next_frame()?.unwrap();
        assert_eq!(first.delay, 10);
        assert_eq!(&first.buffer[..4], &[255, 0, 0, 255]);
        let next = decoder.read_next_frame()?.unwrap();
        assert_eq!(next.delay, 20);
        assert_eq!(&next.buffer[..4], &[0, 0, 255, 255]);
        assert!(decoder.read_next_frame()?.is_none());
        drop(decoder);
        fs::remove_file(path)?;
        Ok(())
    }
}
