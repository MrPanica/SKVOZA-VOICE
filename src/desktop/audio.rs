use skvoza_voice::{Convert, FileSpeech, LIMIT, RATE, Speech};
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
    mpsc::{self, Receiver, SyncSender, TrySendError},
};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Source {
    pub id: String,
    pub name: String,
}
impl Source {
    fn new(id: String, name: &str) -> Self {
        Self {
            id,
            name: name.split_whitespace().collect::<Vec<_>>().join(" "),
        }
    }
}
pub fn sources() -> Vec<Source> {
    let mut list = vec![Source::new(String::new(), "Системный микрофон")];
    enumerate(&mut list);
    list
}
#[cfg(any(windows, target_os = "macos"))]
fn enumerate(list: &mut Vec<Source>) {
    use cpal::traits::{DeviceTrait, HostTrait};
    let host = cpal::default_host();
    if let Some(device) = host.default_input_device()
        && let Ok(desc) = device.description()
    {
        list[0].name = format!("Системный · {}", desc.name());
    }
    let Ok(devices) = host.input_devices() else {
        return;
    };
    for d in devices {
        if let (Ok(id), Ok(desc)) = (d.id(), d.description()) {
            let id = id.to_string();
            if !list.iter().any(|d| d.id == id) {
                list.push(Source::new(id, desc.name()));
            }
        }
    }
}
#[cfg(target_os = "linux")]
fn enumerate(list: &mut Vec<Source>) {
    use serde_json::Value;
    use std::process::Command;
    // Keep stable names, not transient server indices. Prefer the same backend as capture.
    for (tool, args) in [
        ("pactl", &["-f", "json", "list", "sources"][..]),
        ("pw-dump", &[][..]),
    ] {
        let Ok(result) = Command::new(tool).args(args).output() else {
            continue;
        };
        let Ok(Value::Array(rows)) = serde_json::from_slice(&result.stdout) else {
            continue;
        };
        for r in rows {
            let (backend, id, label) = if tool == "pactl" {
                let Some(name) = r["name"].as_str() else {
                    continue;
                };
                if name.ends_with(".monitor")
                    || r["monitor_of_sink"]
                        .as_str()
                        .is_some_and(|s| s != "n/a" && !s.is_empty())
                {
                    continue;
                }
                ("parec", name, r["description"].as_str())
            } else {
                let p = &r["info"]["props"];
                if p["media.class"] != "Audio/Source" {
                    continue;
                }
                let Some(name) = p["node.name"].as_str() else {
                    continue;
                };
                ("pw-record", name, p["node.description"].as_str())
            };
            list.push(Source::new(format!("{backend}:{id}"), label.unwrap_or(id)));
        }
        if list.len() > 1 {
            return;
        }
    }
    if let Ok(result) = Command::new("arecord").arg("-L").output() {
        for line in String::from_utf8_lossy(&result.stdout).lines() {
            if line.starts_with("plughw:") || line.starts_with("sysdefault:") {
                list.push(Source::new(format!("arecord:{line}"), line));
            }
        }
    }
}
#[test]
#[cfg(any(windows, target_os = "macos"))]
#[ignore = "input device inventory without starting a stream"]
fn resolve_microphones() {
    use cpal::traits::{DeviceTrait, HostTrait};
    let devices = sources();
    assert!(devices[0].id.is_empty());
    let host = cpal::default_host();
    for device in &devices[1..] {
        let id = device.id.parse().unwrap();
        assert!(host.device_by_id(&id).unwrap().supports_input());
        assert!(!device.name.is_empty());
    }
    println!("Available named inputs: {}", devices.len() - 1);
}
pub enum Event {
    Ready,
    Level(f32),
    Preview(String, String),
    Complete(Result<String, String>),
}
pub struct Recording {
    pub rx: Receiver<Event>,
    stop: Arc<AtomicU8>,
}
impl Recording {
    pub fn spawn(lang: usize, source: String, live: bool) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicU8::new(0));
        let flag = stop.clone();
        std::thread::Builder::new()
            .name("dictation".into())
            .stack_size(12 * 1024 * 1024)
            .spawn(move || {
                let result = std::panic::catch_unwind(|| listen(lang, &source, live, &flag, &tx))
                    .unwrap_or_else(|_| Err("Ошибка распознавания".into()));
                let _ = tx.send(Event::Complete(result));
            })
            .map_err(|e| e.to_string())?;
        Ok(Self { rx, stop })
    }
    pub fn finish(&self) {
        self.stop.store(1, Ordering::Release);
    }
}
impl Drop for Recording {
    fn drop(&mut self) {
        self.stop.store(2, Ordering::Release);
    }
}
type Packet = Vec<f32>;

// Count converted samples, including the last partial packet and FIR tail.
// The same budget applies to queued packets drained after the stop hotkey.
struct CaptureBuffer {
    cv: Convert,
    samples: Vec<f32>,
    remaining: usize,
}

impl CaptureBuffer {
    fn new(rate: u32) -> Result<Self, String> {
        Ok(Self {
            cv: Convert::new(rate)?,
            samples: Vec::with_capacity(RATE / 10),
            remaining: LIMIT,
        })
    }

    fn push(&mut self, packet: &[f32]) {
        if self.remaining == 0 {
            return;
        }
        let start = self.samples.len();
        self.cv.push_into(packet, &mut self.samples);
        self.samples.truncate(start + self.remaining);
        self.remaining -= self.samples.len() - start;
    }

    fn flush(&mut self) {
        if self.remaining != 0 {
            let tail = self.cv.flush();
            let n = tail.len().min(self.remaining);
            self.samples.extend_from_slice(&tail[..n]);
            self.remaining -= n;
        }
    }
}

// When the user requests only the final text, skip the live decoder. The
// full-context decoder still processes complete phrases during recording.
enum Decoder {
    Live(Box<Speech>),
    Final(Box<FileSpeech>),
}

impl Decoder {
    fn new(lang: usize, live: bool) -> Result<Self, String> {
        if live {
            Ok(Self::Live(Box::new(Speech::new(lang)?)))
        } else {
            Ok(Self::Final(Box::new(FileSpeech::new(RATE as u32, lang)?)))
        }
    }

    fn push(&mut self, data: &[f32], preview: Option<&mpsc::Sender<Event>>) {
        match self {
            Self::Live(speech) => {
                if let Some(tx) = preview {
                    if let Some((draft, committed)) = speech.push_preview(data) {
                        let _ = tx.send(Event::Preview(draft, committed));
                    }
                } else {
                    speech.push(data);
                }
            }
            Self::Final(speech) => speech.push(data),
        }
    }

    fn finish(self) -> String {
        match self {
            Self::Live(speech) => speech.finish(),
            Self::Final(speech) => speech.finish(),
        }
    }
}

fn listen(
    lang: usize,
    source: &str,
    live: bool,
    flag: &Arc<AtomicU8>,
    tx: &mpsc::Sender<Event>,
) -> Result<String, String> {
    let (send, recv) = mpsc::sync_channel::<Packet>(256);
    let broken = Arc::new(AtomicU8::new(0));
    if flag.load(Ordering::Acquire) != 0 {
        return Ok(String::new());
    }
    #[cfg(target_os = "macos")]
    {
        super::mac::microphone()?;
        if flag.load(Ordering::Acquire) != 0 {
            return Ok(String::new());
        }
    }
    #[cfg(not(test))]
    let (stream, rate) = open(source, send, broken.clone(), flag.clone())?;
    #[cfg(test)]
    let (stream, rate): (Box<dyn std::any::Any>, u32) =
        if let Ok(path) = std::env::var("GOVORI_TEST_WAV") {
            let mut wav = hound::WavReader::open(path).unwrap();
            let rate = wav.spec().sample_rate;
            let channels = wav.spec().channels as usize;
            let samples: Vec<_> = wav
                .samples::<i16>()
                .map(|n| n.unwrap() as f32 / 32768.)
                .collect();
            let mono: Vec<_> = samples
                .chunks_exact(channels)
                .map(|p| p.iter().sum::<f32>() / channels as f32)
                .collect();
            for p in mono.chunks((rate / 20) as usize) {
                deliver(&send, &broken, p.to_vec());
            }
            (Box::new(send), rate)
        } else {
            let (s, r) = open(source, send, broken.clone(), flag.clone())?;
            (Box::new(s), r)
        };
    let mut audio = CaptureBuffer::new(rate)?;
    let _ = tx.send(Event::Ready);
    let mut speech = Decoder::new(lang, live)?;
    let mut last_packet = Instant::now();
    let failure = loop {
        match flag.load(Ordering::Acquire) {
            2 => return Ok(String::new()),
            1 => break None,
            _ => {}
        }
        if broken.load(Ordering::Relaxed) != 0 {
            break Some("Потерян сигнал с микрофона");
        }
        match recv.recv_timeout(Duration::from_millis(25)) {
            Ok(chunk) => {
                audio.push(&chunk);
                last_packet = Instant::now();
            }
            Err(_) if flag.load(Ordering::Acquire) != 0 => break None,
            Err(mpsc::RecvTimeoutError::Disconnected) => break Some("Микрофон отключён"),
            Err(_) if last_packet.elapsed() > Duration::from_secs(5) => {
                break Some("Нет данных с микрофона");
            }
            Err(_) => continue,
        }
        let buf = &mut audio.samples;
        if buf.len() < RATE / 25 && audio.remaining != 0 {
            continue;
        }
        let rms = (buf.iter().map(|x| x * x).sum::<f32>() / (buf.len() as f32)).sqrt();
        // Send the level independently of transcript changes and before inference.
        let _ = tx.send(Event::Level(rms));
        speech.push(buf, Some(tx));
        buf.clear();
        if audio.remaining == 0 {
            break None;
        }
    };
    // A simultaneous stop must not turn a queue overflow into a successful recording.
    let failure = failure
        .or_else(|| (broken.load(Ordering::Relaxed) != 0).then_some("Потерян сигнал с микрофона"));
    drop(stream);
    // Finish packets received up to the hotkey. A disconnect after shutdown is expected.
    for packet in recv.try_iter() {
        if flag.load(Ordering::Acquire) == 2 {
            return Ok(String::new());
        }
        if audio.remaining == 0 {
            break;
        }
        audio.push(&packet);
        if audio.samples.len() >= RATE / 25 {
            speech.push(&audio.samples, None);
            audio.samples.clear();
        }
    }
    if flag.load(Ordering::Acquire) == 2 {
        return Ok(String::new());
    }
    audio.flush();
    if !audio.samples.is_empty() {
        speech.push(&audio.samples, None);
    }
    let text = speech.finish();
    if let Some(reason) = failure {
        // Make interrupted dictation recoverable without inserting it.
        if !text.is_empty() {
            let _ = tx.send(Event::Preview(text, String::new()));
        }
        return Err(reason.into());
    }
    Ok(text)
}

fn deliver(send: &SyncSender<Packet>, broken: &AtomicU8, samples: Vec<f32>) {
    if let Err(TrySendError::Full(_)) = send.try_send(samples) {
        broken.store(1, Ordering::Relaxed);
    }
}

#[cfg(any(windows, target_os = "macos"))]
fn open(
    source: &str,
    send: SyncSender<Packet>,
    broken: Arc<AtomicU8>,
    stop: Arc<AtomicU8>,
) -> Result<(cpal::Stream, u32), String> {
    use cpal::{
        SampleFormat as F,
        traits::{DeviceTrait, HostTrait, StreamTrait},
    };
    let host = cpal::default_host();
    let device = if source.is_empty() {
        host.default_input_device().ok_or("Микрофон не найден")?
    } else {
        let id = source.parse().map_err(|_| "Выберите микрофон заново")?;
        host.device_by_id(&id)
            .filter(|d| d.supports_input())
            .ok_or("Выбранный микрофон отключён")?
    };
    let config = device
        .default_input_config()
        .map_err(|_| "Микрофон недоступен")?;
    let rate = config.sample_rate();
    let ch = config.channels() as usize;
    let err = broken.clone();
    let on_error = move |e: cpal::Error| {
        if !matches!(
            e.kind(),
            cpal::ErrorKind::RealtimeDenied | cpal::ErrorKind::Xrun
        ) {
            err.store(1, Ordering::Relaxed);
        }
    };
    macro_rules! input {
        ($ty:ty) => {
            device.build_input_stream(
                config.into(),
                move |data: &[$ty], _| {
                    if stop.load(Ordering::Acquire) != 0 {
                        return;
                    }
                    let mono = data
                        .chunks_exact(ch)
                        .map(|frame| {
                            use cpal::Sample;
                            (frame.iter().map(|v| v.to_sample::<f32>()).sum::<f32>() / ch as f32)
                                .clamp(-1., 1.)
                        })
                        .collect();
                    deliver(&send, &broken, mono);
                },
                on_error,
                None,
            )
        };
    }
    let stream = match config.sample_format() {
        F::I8 => input!(i8),
        F::I16 => input!(i16),
        F::I24 => input!(cpal::I24),
        F::I32 => input!(i32),
        F::U8 => input!(u8),
        F::U16 => input!(u16),
        F::U32 => input!(u32),
        F::F32 => input!(f32),
        F::F64 => input!(f64),
        _ => return Err("Неподдерживаемый формат звука".into()),
    }
    .map_err(|_| "Проверьте доступ к микрофону")?;
    stream.play().map_err(|_| "Не удалось начать запись")?;
    Ok((stream, rate))
}

#[cfg(target_os = "linux")]
struct AudioPipe(std::process::Child);
#[cfg(target_os = "linux")]
impl Drop for AudioPipe {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(target_os = "linux")]
fn open(
    source: &str,
    send: SyncSender<Packet>,
    broken: Arc<AtomicU8>,
    stop: Arc<AtomicU8>,
) -> Result<(AudioPipe, u32), String> {
    use std::{
        io::Read,
        process::{Command, Stdio},
    };
    // Use the system audio server's converter, without shipping a second copy of ALSA.
    let commands: &[(&str, &[&str])] = &[
        (
            "parec",
            &[
                "--raw",
                "--channels=1",
                "--format=s16le",
                "--rate=16000",
                "--latency-msec=40",
            ],
        ),
        (
            "pw-record",
            &["--rate=16000", "--channels=1", "--format=s16", "-"],
        ),
        (
            "arecord",
            &["-q", "-t", "raw", "-r", "16000", "-f", "S16_LE", "-c", "1"],
        ),
    ];
    for &(bin, args) in commands {
        let mut command = Command::new(bin);
        if !source.is_empty() {
            let Some((backend, id)) = source.split_once(':') else {
                continue;
            };
            if backend != bin {
                continue;
            }
            match bin {
                "parec" => {
                    command.arg(format!("--device={id}"));
                }
                "pw-record" => {
                    command.arg(format!("--target={id}"));
                }
                "arecord" => {
                    command.args(["-D", id]);
                }
                _ => continue,
            }
        }
        let Ok(child) = command
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
        else {
            continue;
        };
        let mut stream = AudioPipe(child);
        std::thread::sleep(Duration::from_millis(70));
        if !matches!(stream.0.try_wait(), Ok(None)) {
            continue;
        }
        let mut out = stream.0.stdout.take().unwrap();
        std::thread::spawn(move || {
            let mut buf = [0u8; 1280];
            while out.read_exact(&mut buf).is_ok() {
                if stop.load(Ordering::Acquire) != 0 {
                    break;
                }
                let samples = buf
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|x| i16::from_le_bytes([x[0], x[1]]) as f32 / 32768.)
                    .collect();
                deliver(&send, &broken, samples);
            }
        });
        return Ok((stream, RATE as u32));
    }
    Err(if source.is_empty() {
        "Нужен parec, pw-record или arecord"
    } else {
        "Выбранный микрофон недоступен"
    }
    .into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "set GOVORI_TEST_WAV to a 2–10 s English PCM16 clip and SKVOZA_EXPECTED to its transcript"]
    fn dictation_from_wav_in_both_modes() {
        let expected = std::env::var("SKVOZA_EXPECTED").unwrap();
        let path = std::env::var("GOVORI_TEST_WAV").unwrap();
        let wav = hound::WavReader::open(path).unwrap();
        let duration = wav.duration() as f64 / wav.spec().sample_rate as f64;
        assert!((2.0..=10.0).contains(&duration));
        let stop_after = (duration * 15.) as usize;
        skvoza_voice::models().unwrap();
        for live in [true, false] {
            let started = Instant::now();
            let recording = Recording::spawn(1, String::new(), live).unwrap();
            let mut previews = 0;
            let mut ready = false;
            let mut levels = 0;
            loop {
                match recording.rx.recv_timeout(Duration::from_secs(10)).unwrap() {
                    Event::Ready => ready = true,
                    Event::Level(_) => {
                        assert!(ready);
                        levels += 1;
                        if levels == stop_after {
                            // The last quarter is queued. Stop must preserve it.
                            recording.finish();
                        }
                    }
                    Event::Preview(t, _) if !t.is_empty() => previews += 1,
                    Event::Preview(_, _) => {}
                    Event::Complete(result) => {
                        assert_eq!(result.unwrap(), expected);
                        assert!(levels >= stop_after);
                        assert_eq!(previews > 0, live);
                        println!(
                            "live={live}, {previews} previews, elapsed={:?}",
                            started.elapsed()
                        );
                        break;
                    }
                }
            }
        }
    }

    #[test]
    fn both_modes_handle_silence_without_text() {
        let (tx, rx) = mpsc::channel();
        for live in [true, false] {
            let mut decoder = Decoder::new(0, live).unwrap();
            for _ in 0..15 {
                decoder.push(&[0.; RATE / 25], Some(&tx));
            }
            assert!(decoder.finish().is_empty());
            for event in rx.try_iter() {
                assert!(
                    matches!(event, Event::Preview(t,c) if live && t.is_empty() && c.is_empty())
                );
            }
        }
    }

    #[test]
    fn stopped_before_opening_never_starts_capture() {
        let (tx, _) = mpsc::channel();
        for state in [1, 2] {
            let flag = Arc::new(AtomicU8::new(state));
            assert_eq!(listen(0, "missing", true, &flag, &tx), Ok(String::new()));
        }
    }

    #[test]
    fn limit_includes_queued_audio_and_filter_tail() {
        for rate in [8000, 16000, 44100, 48000, 384000] {
            let mut audio = CaptureBuffer::new(rate).unwrap();
            audio.remaining = 637;
            audio.push(&vec![0.4; rate as usize / 50]);
            let first = audio.samples.len();
            assert!(first > 0 && first < 637);
            audio.samples.clear();
            audio.push(&vec![0.1; rate as usize / 50]);
            audio.flush();
            assert_eq!(first + audio.samples.len(), 637);

            let mut audio = CaptureBuffer::new(rate).unwrap();
            audio.remaining = 20;
            audio.push(&[0.1; 640]);
            audio.push(&[0.2; 640]);
            audio.flush();
            assert_eq!(audio.samples.len(), 20);
            assert_eq!(audio.remaining, 0);
        }
    }

    #[test]
    fn overflow_is_reported() {
        let (tx, _rx) = mpsc::sync_channel(1);
        let b = AtomicU8::new(0);
        deliver(&tx, &b, vec![0.]);
        deliver(&tx, &b, vec![1.]);
        assert_eq!(b.load(Ordering::Relaxed), 1);
    }
}
