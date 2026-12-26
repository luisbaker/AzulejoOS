// SPDX-License-Identifier: MIT
//! Microphone capture and WAV finalization on a worker thread.

use std::{
    io,
    path::PathBuf,
    sync::{
        mpsc::{self, Receiver, Sender},
        Arc,
    },
};

#[cfg(any(target_os = "linux", test))]
use std::{
    fs::{self, File},
    io::{BufWriter, Seek, SeekFrom, Write},
    path::Path,
    sync::mpsc::RecvTimeoutError,
    thread,
    time::Duration,
};

#[cfg(any(target_os = "linux", test))]
use crate::model::wav_header;

#[cfg(target_os = "linux")]
mod alsa;

pub(super) const SAMPLE_RATE: u32 = 16_000;
pub(super) const CHANNELS: u16 = 1;
pub(super) const BITS_PER_SAMPLE: u16 = 16;
#[cfg(any(target_os = "linux", test))]
const FRAME_BYTES: usize = (CHANNELS * BITS_PER_SAMPLE / 8) as usize;

pub(super) type Notify = Arc<dyn Fn() + Send + Sync>;

pub(super) enum Action {
    Pause,
    Resume,
    Finish,
}

#[derive(Clone, Copy)]
pub(super) struct WavInfo {
    pub size_bytes: u64,
    pub duration_s: u64,
}

#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
pub(super) enum Event {
    Recording,
    Paused,
    ResumeFailed(io::Error),
    Finished(WavInfo),
}

pub(super) struct Capture {
    actions: Sender<Action>,
    events: Receiver<io::Result<Event>>,
}

impl Capture {
    #[cfg(target_os = "linux")]
    pub fn start(path: PathBuf, notify: Option<Notify>) -> io::Result<Self> {
        Self::spawn(path, notify, alsa::Input::open)
    }

    #[cfg(not(target_os = "linux"))]
    pub fn start(_path: PathBuf, _notify: Option<Notify>) -> io::Result<Self> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Audio capture is unavailable on this platform",
        ))
    }

    pub fn send(&self, action: Action) -> io::Result<()> {
        self.actions
            .send(action)
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "Audio capture worker stopped"))
    }

    pub fn poll(&self) -> io::Result<Option<Event>> {
        match self.events.try_recv() {
            Ok(result) => result.map(Some),
            Err(mpsc::TryRecvError::Empty) => Ok(None),
            Err(mpsc::TryRecvError::Disconnected) => Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "Audio capture worker stopped",
            )),
        }
    }

    #[cfg(any(target_os = "linux", test))]
    fn spawn<T: Input>(
        path: PathBuf,
        notify: Option<Notify>,
        mut open: impl FnMut() -> io::Result<T> + Send + 'static,
    ) -> io::Result<Self> {
        let (actions, inbox) = mpsc::channel();
        let (sender, events) = mpsc::channel();
        let outbox = Events { sender, notify };
        thread::Builder::new()
            .name("recorder-capture".into())
            .spawn(move || {
                if let Err(error) = record(&path, &inbox, &outbox, &mut open) {
                    outbox.send(Err(error));
                }
            })?;
        Ok(Self { actions, events })
    }
}

#[cfg(any(target_os = "linux", test))]
struct Events {
    sender: Sender<io::Result<Event>>,
    notify: Option<Notify>,
}

#[cfg(any(target_os = "linux", test))]
impl Events {
    fn send(&self, event: io::Result<Event>) -> bool {
        if self.sender.send(event).is_err() {
            return false;
        }
        if let Some(notify) = &self.notify {
            notify();
        }
        true
    }
}

#[cfg(any(target_os = "linux", test))]
trait Input {
    /// Reads little-endian PCM. A temporarily empty input returns zero.
    fn read(&mut self, pcm: &mut [u8]) -> io::Result<usize>;
}

#[cfg(any(target_os = "linux", test))]
#[repr(align(2))]
struct Samples([u8; 320 * FRAME_BYTES]);

#[cfg(any(target_os = "linux", test))]
fn record<T: Input>(
    path: &Path,
    inbox: &Receiver<Action>,
    outbox: &Events,
    open: &mut impl FnMut() -> io::Result<T>,
) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let file = File::create_new(path)?;
    let mut wav = Wav {
        file: BufWriter::new(file),
        bytes: 0,
    };
    let outcome = wav
        .write_header()
        .and_then(|()| open())
        .and_then(|input| capture(&mut wav, input, inbox, outbox, open));
    drop(wav);
    let error = match outcome {
        Ok(Some(info)) if outbox.send(Ok(Event::Finished(info))) => return Ok(()),
        Ok(_) => Ok(()),
        Err(error) => Err(error),
    };
    let _ = fs::remove_file(path);
    error
}

#[cfg(any(target_os = "linux", test))]
fn capture<T: Input>(
    wav: &mut Wav,
    input: T,
    inbox: &Receiver<Action>,
    outbox: &Events,
    open: &mut impl FnMut() -> io::Result<T>,
) -> io::Result<Option<WavInfo>> {
    if !outbox.send(Ok(Event::Recording)) {
        return Ok(None);
    }
    let mut input = Some(input);
    let mut pcm = Samples([0; 320 * FRAME_BYTES]);
    loop {
        let action = if let Some(stream) = input.as_mut() {
            match inbox.try_recv() {
                Ok(action) => action,
                Err(mpsc::TryRecvError::Disconnected) => return Ok(None),
                Err(mpsc::TryRecvError::Empty) => {
                    let bytes = stream.read(&mut pcm.0)?;
                    if bytes != 0 {
                        wav.append(&pcm.0[..bytes])?;
                        continue;
                    }
                    match inbox.recv_timeout(Duration::from_millis(10)) {
                        Ok(action) => action,
                        Err(RecvTimeoutError::Disconnected) => return Ok(None),
                        Err(RecvTimeoutError::Timeout) => continue,
                    }
                }
            }
        } else {
            match inbox.recv() {
                Ok(action) => action,
                Err(_) => return Ok(None),
            }
        };
        let event = match action {
            Action::Pause => {
                // Close the capture stream before acknowledging the pause.
                drop(input.take());
                Event::Paused
            }
            Action::Resume => match open() {
                Ok(stream) => {
                    input = Some(stream);
                    Event::Recording
                }
                Err(error) => Event::ResumeFailed(error),
            },
            Action::Finish => {
                drop(input.take());
                return wav.finish().map(Some);
            }
        };
        if !outbox.send(Ok(event)) {
            return Ok(None);
        }
    }
}

#[cfg(any(target_os = "linux", test))]
struct Wav {
    file: BufWriter<File>,
    bytes: u32,
}

#[cfg(any(target_os = "linux", test))]
impl Wav {
    fn write_header(&mut self) -> io::Result<()> {
        self.file.write_all(&wav_header(
            SAMPLE_RATE,
            CHANNELS,
            BITS_PER_SAMPLE,
            self.bytes,
        ))
    }

    fn append(&mut self, pcm: &[u8]) -> io::Result<()> {
        let bytes = self
            .bytes
            .checked_add(pcm.len() as u32)
            .filter(|n| *n <= u32::MAX - 36)
            .ok_or_else(|| io::Error::other("Audio exceeds the WAV size limit"))?;
        self.file.write_all(pcm)?;
        self.bytes = bytes;
        Ok(())
    }

    fn finish(&mut self) -> io::Result<WavInfo> {
        if self.bytes == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Audio capture produced no samples",
            ));
        }
        self.file.seek(SeekFrom::Start(0))?;
        self.write_header()?;
        self.file.flush()?;
        let bytes = u64::from(self.bytes);
        Ok(WavInfo {
            size_bytes: 44 + bytes,
            duration_s: bytes / (SAMPLE_RATE as u64 * FRAME_BYTES as u64),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn event(capture: &Capture) -> io::Result<Event> {
        capture.events.recv_timeout(Duration::from_secs(5)).unwrap()
    }

    struct TestInput {
        first: Option<u16>,
        reads: Sender<()>,
        closed: Arc<AtomicUsize>,
    }

    impl Input for TestInput {
        fn read(&mut self, pcm: &mut [u8]) -> io::Result<usize> {
            let Some(sample) = self.first.take() else {
                return Ok(0);
            };
            pcm[..2].copy_from_slice(&sample.to_le_bytes());
            self.reads.send(()).unwrap();
            Ok(2)
        }
    }

    impl Drop for TestInput {
        fn drop(&mut self) {
            self.closed.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn pausing_releases_capture_and_resuming_writes_only_fresh_samples() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("capture.wav");
        let closed = Arc::new(AtomicUsize::new(0));
        let (reads, read) = mpsc::channel();
        let capture = Capture::spawn(path.clone(), None, {
            let closed = closed.clone();
            let mut segment = 0;
            move || {
                segment += 1;
                Ok(TestInput {
                    first: Some(segment),
                    reads: reads.clone(),
                    closed: closed.clone(),
                })
            }
        })
        .unwrap();

        assert!(matches!(event(&capture), Ok(Event::Recording)));
        read.recv_timeout(Duration::from_secs(5)).unwrap();
        capture.send(Action::Pause).unwrap();
        assert!(matches!(event(&capture), Ok(Event::Paused)));
        assert_eq!(closed.load(Ordering::SeqCst), 1);
        assert!(matches!(read.try_recv(), Err(mpsc::TryRecvError::Empty)));

        capture.send(Action::Resume).unwrap();
        assert!(matches!(event(&capture), Ok(Event::Recording)));
        read.recv_timeout(Duration::from_secs(5)).unwrap();
        capture.send(Action::Finish).unwrap();
        let Ok(Event::Finished(wav)) = event(&capture) else {
            panic!("capture did not finalize");
        };
        assert_eq!(closed.load(Ordering::SeqCst), 2);
        assert_eq!(wav.size_bytes, 48);
        let bytes = fs::read(path).unwrap();
        assert_eq!(
            &bytes[..44],
            &wav_header(SAMPLE_RATE, CHANNELS, BITS_PER_SAMPLE, 4)
        );
        assert_eq!(&bytes[44..], &[1, 0, 2, 0]);
    }

    #[test]
    fn failed_resume_preserves_the_paused_recording() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("capture.wav");
        let closed = Arc::new(AtomicUsize::new(0));
        let (reads, read) = mpsc::channel();
        let mut initial = Some(TestInput {
            first: Some(5),
            reads,
            closed,
        });
        let capture = Capture::spawn(path.clone(), None, move || {
            initial
                .take()
                .ok_or_else(|| io::Error::other("Microphone disconnected"))
        })
        .unwrap();

        assert!(matches!(event(&capture), Ok(Event::Recording)));
        read.recv_timeout(Duration::from_secs(5)).unwrap();
        capture.send(Action::Pause).unwrap();
        assert!(matches!(event(&capture), Ok(Event::Paused)));
        capture.send(Action::Resume).unwrap();
        assert!(matches!(event(&capture), Ok(Event::ResumeFailed(_))));
        capture.send(Action::Finish).unwrap();
        assert!(matches!(event(&capture), Ok(Event::Finished(_))));
        assert_eq!(&fs::read(path).unwrap()[44..], &[5, 0]);
    }

    struct EmptyInput;

    impl Input for EmptyInput {
        fn read(&mut self, _pcm: &mut [u8]) -> io::Result<usize> {
            Ok(0)
        }
    }

    #[test]
    fn empty_real_capture_is_not_saved_as_silence() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("capture.wav");
        let capture = Capture::spawn(path.clone(), None, || Ok(EmptyInput)).unwrap();
        assert!(matches!(event(&capture), Ok(Event::Recording)));
        capture.send(Action::Finish).unwrap();
        assert!(
            matches!(event(&capture), Err(error) if error.kind() == io::ErrorKind::InvalidData)
        );
        assert!(!path.exists());
    }

    struct FailingInput;

    impl Input for FailingInput {
        fn read(&mut self, _pcm: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("Microphone disconnected"))
        }
    }

    #[test]
    fn input_failure_discards_partial_output() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("capture.wav");
        let capture = Capture::spawn(path.clone(), None, || Ok(FailingInput)).unwrap();
        assert!(matches!(event(&capture), Ok(Event::Recording)));
        assert!(event(&capture).is_err());
        assert!(!path.exists());
    }
}
