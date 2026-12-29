//! cargo run --release --example check -- sample.wav ru
use skvoza_voice::{FileSpeech, LANG};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [path, lang] = args.as_slice() else {
        return Err("Usage: check <audio.wav> <ru|en|uk>".into());
    };
    let lang = LANG
        .iter()
        .position(|l| *lang == *l)
        .ok_or("ru / en / uk")?;
    let mut wav = hound::WavReader::open(path)?;
    let spec = wav.spec();
    if spec.bits_per_sample != 16
        || spec.sample_format != hound::SampleFormat::Int
        || spec.channels == 0
    {
        return Err("Expected PCM16 WAV with at least one channel".into());
    }
    let duration = wav.duration() as f64 / spec.sample_rate as f64;
    let t = std::time::Instant::now();
    let mut speech = FileSpeech::new(spec.sample_rate, lang)?;
    eprintln!("Loaded in {:?}", t.elapsed());
    let t = std::time::Instant::now();
    let mut mono = Vec::with_capacity(4096);
    let mut samples = wav.samples::<i16>();
    while let Some(sample) = samples.next() {
        let mut sum = sample? as f32;
        for _ in 1..spec.channels {
            sum += samples.next().ok_or("Incomplete WAV frame")?? as f32;
        }
        mono.push(sum / (32768. * spec.channels as f32));
        if mono.len() == 4096 {
            speech.push(&mono);
            mono.clear();
        }
    }
    speech.push(&mono);
    let text = speech.finish();
    eprintln!("{duration:.2}s audio decoded in {:?}", t.elapsed());
    println!("{text}");
    Ok(())
}
