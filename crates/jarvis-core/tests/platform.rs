use jarvis_core::*;
#[test]
fn redacted_even_when_nested() {
    let value = Secret::new("JARVIS_CANARY_SECRET_7f3a91");
    assert!(format!("{value} {value:?} {value:#?} {:?}", Some(&value)) == "*** *** *** Some(***)");
}
#[test]
fn deterministic_platform() {
    let mut fake = Fake::default();
    assert!(fake.read("missing").is_err());
    fake.files.insert("fixture".into(), b"ok".to_vec());
    fake.online = true;
    fake.pid = 42;
    fake.elapsed_ms = 17;
    fake.samples = vec![1, -1];
    assert_eq!(fake.read("fixture").unwrap(), b"ok");
    assert!(fake.reachable("127.0.0.1:80".parse().unwrap()));
    assert_eq!(fake.pid(), 42);
    assert_eq!(fake.elapsed_ms(), 17);
    assert_eq!(fake.capture().unwrap(), [1, -1]);
    fake.samples.resize(MAX_SAMPLES + 1, 0);
    assert!(fake.capture().is_err());
}

#[test]
fn system_reads_pcm_and_rejects_partial_samples() {
    let path = std::env::temp_dir().join(format!("jarvis-pcm-{}", std::process::id()));
    let system = System::new(path.clone());
    let mut file = std::fs::File::create_new(&path).unwrap();
    use std::io::Write;
    file.write_all(&[0, 1, 255, 255]).unwrap();
    assert_eq!(system.capture().unwrap(), [256, -1]);
    file.write_all(&[0]).unwrap();
    assert_eq!(system.capture(), Err(Error::InvalidPcm));
    file.set_len((MAX_SAMPLES * 2 + 1) as u64).unwrap();
    assert_eq!(system.capture(), Err(Error::TooLarge));
    std::fs::remove_file(path).unwrap();
}
