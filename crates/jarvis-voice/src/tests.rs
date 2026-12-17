use super::*;
fn fixtures() -> [Vec<u8>; 2] {
    let clean = include_bytes!("clean.wav").to_vec();
    let mut noisy = clean.clone();
    let mut seed = 7u32;
    for pair in noisy[44..].as_chunks_mut::<2>().0 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let n = i16::from_le_bytes([pair[0], pair[1]]).saturating_add((seed >> 20) as i16 - 2048);
        pair.copy_from_slice(&n.to_le_bytes());
    }
    [clean, noisy]
}
const GOLD:&str="and so my fellow americans ask not what your country can do for you ask what you can do for your country";
fn errors(words: &str) -> usize {
    let mut row: Vec<_> = (0..=GOLD.split_whitespace().count()).collect();
    for word in words.split_whitespace() {
        let mut prev = row[0];
        row[0] += 1;
        for (i, w) in GOLD.split_whitespace().enumerate() {
            let cost = prev
                + usize::from(
                    w != word
                        .trim_matches(|c: char| !c.is_alphabetic())
                        .to_lowercase(),
                );
            prev = row[i + 1];
            row[i + 1] = cost.min(1 + prev.min(row[i]));
        }
    }
    row[row.len() - 1]
}
#[test]
fn keys() {
    let mut b = Button::default();
    assert_eq!(
        event("[  1.000000] /dev/input/event2: 0001 0072 00000001", 114),
        Some(true)
    );
    assert_eq!(event("0001 0072 00000002", 114), None);
    assert_eq!(b.tick(Some(true), 1), Action::Interrupt);
    assert_eq!(b.tick(None, 700), Action::Idle);
    assert_eq!(b.tick(None, 701), Action::Start);
    assert_eq!(b.tick(Some(false), 750), Action::Stop);
    b.tap = true;
    assert_eq!(b.tick(Some(true), 800), Action::Start);
    assert_eq!(b.tick(Some(false), 900), Action::Idle);
    assert_eq!(b.tick(Some(true), 950), Action::Stop);
}
#[test]
fn speech_table() {
    for (s, want) in [
        ("42 kg", "forty two kilograms"),
        ("2026-12-14", "December fourteen twenty twenty six"),
        ("API", "A P I"),
        ("https://example.org", "example dot org"),
        ("5km", "five kilometers"),
    ] {
        assert_eq!(normalize(s), want)
    }
}
fn ffmpeg_present() -> bool {
    std::process::Command::new("ffmpeg")
        .arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}
#[test]
fn opus() {
    if !ffmpeg_present() {
        eprintln!("skipped: ffmpeg with libopus is not installed on this host");
        return;
    }
    let pcm = trim(&fixtures()[0][44..]).unwrap();
    let note = encode(&pcm).unwrap();
    assert!(note.starts_with(b"OggS"));
    let output = decode(&note).unwrap();
    assert!(output.len().abs_diff(pcm.len()) < 640);
    assert!(decode(b"bad").is_err());
}
#[test]
#[ignore = "requires WHISPER_MODEL and whisper-cli"]
fn real_wer() {
    let mut engine = Local::new(std::env::var("WHISPER_MODEL").unwrap());
    for fixture in fixtures() {
        let text = engine.listen(&trim(&fixture[44..]).unwrap(), 2).unwrap();
        println!("word errors {}/22", errors(text.text.expose()));
    }
}
#[test]
fn sequential() {
    use std::cell::Cell;
    struct Mock(Cell<usize>);
    impl Stt for Mock {
        fn listen(&mut self, p: &[u8], _: u32) -> Result<Transcript> {
            assert!(ResourceGovernor::voice_turn().is_none());
            assert!(p.len() > 100000);
            self.0.set(30);
            Ok(Transcript {
                text: Secret::new(GOLD.into()),
                confident: true,
            })
        }
    }
    impl Tts for Mock {
        fn speak(&self, _: &str) -> Result<Vec<u8>> {
            // Governor and heavy slot are free during reply/TTS.
            assert!(ResourceGovernor::voice_turn().is_some());
            let permit = jarvis_core::heavy::acquire(0);
            assert!(permit.is_some());
            drop(permit);
            self.0.set(self.0.get() + 5);
            Ok(vec![1, 2])
        }
    }
    impl AudioOut for Mock {
        fn play(&self, _: &[u8]) -> Result<()> {
            assert_eq!(self.0.get(), 45);
            Ok(())
        }
    }
    let mut m = Mock(Cell::new(0));
    for input in fixtures() {
        turn(&mut m, &input[44..], 1, |m, t| {
            assert_eq!(errors(t.text.expose()), 0);
            assert_eq!(m.0.get(), 30);
            m.0.set(40);
            stream(m, m, "Done.")
        })
        .unwrap();
    }
}

#[test]
fn recorded_touch_does_not_trigger_capture() {
    // Android getevent documentation, Nexus 7 multitouch trace.
    for line in include_str!("getevent.txt").lines() {
        assert!(event(line, 114).is_none());
    }
}
#[test]
fn unavailable_and_denied() {
    assert!(trim(&[0; 32000]).is_err());
    assert!(trim(&vec![1; MAX + 2]).is_err());
    assert!(Mic::None.record(&AtomicBool::new(false)).is_err());
    let p = Pipes::default();
    p.0.store(true, Ordering::Release);
    assert!(matches!(p.run("tinyplay", &[], &[], 0, 1), Err(Cancelled)));
    for (online, allow_public) in [(false, true), (true, false)] {
        let cloud = Cloud {
            endpoint: "https://example.invalid",
            online,
            allow_public,
        };
        assert!(matches!(cloud.public_tts("Hello"), Err(Unavailable)));
        assert!(matches!(
            cloud.public_stt(&fixtures()[0][44..]),
            Err(Unavailable)
        ));
    }
}

#[test]
fn confirmation_requires_valid_token_evidence() {
    let parse = |word: &str, p: f64| {
        parse_transcript(&serde_json::json!({"transcription":[{
            "text":" yes confirm", "tokens":[{"text":" yes","p":0.7},{"text":word,"p":p}]
        }]}))
    };
    assert!(parse(" confirm", 0.95).unwrap().confident);
    assert!(parse(" confirm", 1.2).is_err());
    assert!(parse(" confirm", -0.1).is_err());
    assert!(!parse(" deny", 0.99).unwrap().confident);
}
