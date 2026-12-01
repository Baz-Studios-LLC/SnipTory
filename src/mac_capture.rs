//! Lifecycle and validated frame protocol for the bundled ScreenCaptureKit helper.
use anyhow::{Context, Result, bail, ensure};
use sniptory::gif_stream::{self, Control as EncoderControl, RecordedGif, Sample};
use std::{
    io::{Read, Write},
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

pub fn helper() -> Result<PathBuf> {
    let sibling = std::env::current_exe()?.with_file_name("sniptory-capture");
    #[cfg(test)]
    let sibling = if sibling.is_file() {
        sibling
    } else {
        sibling
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("sniptory-capture")
    };
    ensure!(
        sibling.is_file(),
        "SnipTory's native capture helper is missing. Reinstall the app."
    );
    Ok(sibling)
}

pub struct Recording {
    input: Arc<Mutex<Option<ChildStdin>>>,
}
impl Recording {
    pub fn stop(&self) {
        self.send(b"stop\n");
    }
    fn send(&self, command: &[u8]) {
        if let Some(input) = self.input.lock().unwrap().as_mut() {
            let _ = input.write_all(command);
            let _ = input.flush();
        }
    }
}
impl Drop for Recording {
    fn drop(&mut self) {
        self.input.lock().unwrap().take();
    }
}
// Every error path reaps the helper. In particular, an encoder/disk error must
// not leave a producer blocked forever on its stdout pipe.
struct HelperChild(Child);
impl Drop for HelperChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub fn start(
    root: PathBuf,
    finished: impl FnOnce(Result<Option<RecordedGif>, String>) + Send + 'static,
) -> Result<Recording> {
    start_using(root, &["record"], finished)
}
fn start_using(
    root: PathBuf,
    arguments: &[&str],
    finished: impl FnOnce(Result<Option<RecordedGif>, String>) + Send + 'static,
) -> Result<Recording> {
    let mut child = HelperChild(
        Command::new(helper()?)
            .args(arguments)
            .env("SNIPTORY_PARENT_PID", std::process::id().to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("Could not launch native GIF capture")?,
    );
    let input = Arc::new(Mutex::new(child.0.stdin.take()));
    let recording = Recording {
        input: input.clone(),
    };
    std::thread::Builder::new()
        .name("sniptory-mac-gif".into())
        .spawn(move || {
            let result = (|| -> Result<Option<RecordedGif>> {
                let stderr = child
                    .0
                    .stderr
                    .take()
                    .context("Missing helper diagnostics")?;
                let diagnostics = std::thread::spawn(move || {
                    let mut message = String::new();
                    let _ = stderr.take(65536).read_to_string(&mut message);
                    message
                });
                let mut output = child.0.stdout.take().context("Missing capture stream")?;
                let mut magic = [0; 4];
                let first = output.read(&mut magic[..1])?;
                let result = if first == 0 {
                    Ok(None)
                } else {
                    (|| -> Result<Option<RecordedGif>> {
                        output.read_exact(&mut magic[1..])?;
                        ensure!(&magic == b"SNIP", "Invalid capture stream header");
                        let width = read_u32(&mut output)?;
                        let height = read_u32(&mut output)?;
                        gif_stream::validate_dimensions(width, height)?;
                        let control = EncoderControl::default();
                        let producer_input = input.clone();
                        let abort_input = input.clone();
                        let abort_control = control.clone();
                        let (done_tx, done_rx) = mpsc::channel::<()>();
                        // A static desktop may deliver no further frames. Wake the helper
                        // on encoder failure rather than waiting for another frame to read.
                        let abort = std::thread::spawn(move || {
                            while matches!(
                                done_rx.recv_timeout(Duration::from_millis(50)),
                                Err(mpsc::RecvTimeoutError::Timeout)
                            ) {
                                if abort_control.cancelled() {
                                    if let Some(input) = abort_input.lock().unwrap().as_mut() {
                                        let _ = input.write_all(b"cancel\n");
                                    }
                                    break;
                                }
                            }
                        });
                        let result = gif_stream::record(
                            width,
                            height,
                            root,
                            &control,
                            move |tx, control| {
                                let result = read_frames(&mut output, width, height, &tx, &control);
                                if result.is_err() || control.cancelled() {
                                    if let Some(input) = producer_input.lock().unwrap().as_mut() {
                                        let _ = input.write_all(b"cancel\n");
                                    }
                                }
                                result
                            },
                        );
                        let _ = done_tx.send(());
                        let _ = abort.join();
                        result
                    })()
                };
                if result.is_err() {
                    let _ = child.0.kill();
                }
                let status = child.0.wait()?;
                input.lock().unwrap().take();
                let details = diagnostics.join().unwrap_or_default();
                if !status.success() {
                    bail!(
                        "{}",
                        if details.trim().is_empty() {
                            "Native screen recording failed"
                        } else {
                            details.trim()
                        }
                    );
                }
                result
            })();
            finished(result.map_err(|e| format!("{e:#}")));
        })?;
    Ok(recording)
}
fn read_u32(reader: &mut impl Read) -> Result<u32> {
    let mut bytes = [0; 4];
    reader.read_exact(&mut bytes)?;
    Ok(u32::from_le_bytes(bytes))
}
fn read_u64(reader: &mut impl Read) -> Result<u64> {
    let mut bytes = [0; 8];
    reader.read_exact(&mut bytes)?;
    Ok(u64::from_le_bytes(bytes))
}
fn read_frames(
    reader: &mut impl Read,
    width: u32,
    height: u32,
    tx: &mpsc::SyncSender<Result<Sample, String>>,
    control: &EncoderControl,
) -> Result<()> {
    gif_stream::validate_dimensions(width, height)?;
    let mut previous = 0;
    loop {
        let mut kind = [0];
        reader
            .read_exact(&mut kind)
            .context("Capture stream ended unexpectedly")?;
        let at = read_u64(reader)?;
        ensure!(at >= previous, "Capture clock went backwards");
        previous = at;
        match kind[0] {
            1 => {
                let mut pixels = vec![0; width as usize * height as usize * 4];
                reader.read_exact(&mut pixels)?;
                let sample = Sample {
                    pixels: image::RgbaImage::from_raw(width, height, pixels).unwrap(),
                    at: Duration::from_millis(at),
                };
                match tx.try_send(Ok(sample)) {
                    Ok(()) | Err(mpsc::TrySendError::Full(_)) => {}
                    Err(mpsc::TrySendError::Disconnected(_)) => bail!("GIF encoder stopped"),
                }
                if control.cancelled() {
                    bail!("GIF encoding cancelled");
                }
            }
            2 | 3 => {
                control.finish_at(Duration::from_millis(at));
                if kind[0] == 3 {
                    control.cancel();
                }
                return Ok(());
            }
            _ => bail!("Invalid capture stream record"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Explicit opt-in: accesses the desktop and briefly displays recording controls.
    #[test]
    #[ignore = "requires an active macOS desktop and Screen Recording permission"]
    fn native_recording_survives_history_reopen() -> Result<()> {
        let root =
            std::env::temp_dir().join(format!("sniptory-native-test-{}", std::process::id()));
        let history = sniptory::history::History::open(root.clone())?;
        let (tx, rx) = mpsc::channel();
        let recording = start_using(
            root.join("captures"),
            &["record-test", "100", "100", "320", "180", "2"],
            move |result| {
                let _ = tx.send(result);
            },
        )?;
        let gif = rx
            .recv_timeout(Duration::from_secs(20))?
            .map_err(anyhow::Error::msg)?
            .context("Test recording cancelled")?;
        assert!(gif.width >= 320 && gif.height >= 180);
        assert!(gif.duration_ms >= 1900 && gif.duration_ms < 10000);
        let mut options = gif::DecodeOptions::new();
        options.set_color_output(gif::ColorOutput::RGBA);
        let mut decoder = options.read_info(std::fs::File::open(&gif.path)?)?;
        let mut duration = 0u64;
        let mut frames = 0;
        while let Some(frame) = decoder.read_next_frame()? {
            duration += u64::from(frame.delay) * 10;
            frames += 1;
        }
        assert!(frames > 0);
        assert!(duration.abs_diff(gif.duration_ms) <= 20);
        history.save_gif(&gif)?;
        drop(history);
        let reopened = sniptory::history::History::open(root.clone())?;
        let entries = reopened.list(10)?;
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].duration_ms, Some(gif.duration_ms));
        assert!(reopened.preview(&entries[0])?.width() > 0);
        eprintln!(
            "Native GIF: {}×{}, {frames} frames, {} ms; History reopen passed",
            gif.width, gif.height, gif.duration_ms
        );
        drop(recording);
        drop(decoder);
        drop(reopened);
        std::fs::remove_dir_all(root)?;
        Ok(())
    }
    fn record(kind: u8, time: u64) -> Vec<u8> {
        let mut bytes = vec![kind];
        bytes.extend(time.to_le_bytes());
        bytes
    }
    #[test]
    fn native_protocol_preserves_pixels_and_handles_stop_cancel_and_truncation() -> Result<()> {
        let mut bytes = record(1, 0);
        bytes.extend([10, 20, 30, 255]);
        bytes.extend(record(2, 100));
        let (tx, rx) = mpsc::sync_channel(1);
        read_frames(&mut bytes.as_slice(), 1, 1, &tx, &EncoderControl::default())?;
        assert_eq!(rx.recv()?.unwrap().pixels.as_raw(), &[10, 20, 30, 255]);
        let control = EncoderControl::default();
        read_frames(&mut record(3, 100).as_slice(), 1, 1, &tx, &control)?;
        assert!(control.cancelled());
        assert!(
            read_frames(
                &mut record(1, 0).as_slice(),
                1,
                1,
                &tx,
                &EncoderControl::default()
            )
            .is_err()
        );
        assert!(
            read_frames(
                &mut record(9, 0).as_slice(),
                1,
                1,
                &tx,
                &EncoderControl::default()
            )
            .is_err()
        );
        Ok(())
    }
}
