//! Exercise the shipped process boundary. No credentials in test diagnostics.
use std::{
    fs,
    os::unix::fs::DirBuilderExt,
    process::{Child, Command, Stdio},
    time::Duration,
};
struct Daemon(Child, std::path::PathBuf);
impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
        let _ = fs::remove_dir_all(&self.1);
    }
}
#[test]
fn socket_round_trip() {
    let root = std::env::temp_dir().join(format!("jarvis-gateway-{}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
    let bin = env!("CARGO_BIN_EXE_jarvis");
    let server = Command::new(bin)
        .arg("serve")
        .current_dir(&root)
        .env_clear()
        .env("JARVIS_PORT", "0")
        .spawn()
        .unwrap();
    let mut daemon = Daemon(server, root.clone());
    for _ in 0..100 {
        assert!(daemon.0.try_wait().unwrap().is_none());
        if root.join("jarvis.sock").exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20))
    }
    let call = |args: &[&str], secret: Option<&jarvis_core::Secret<String>>| {
        use std::io::Write;
        let mut child = Command::new(bin)
            .args(args)
            .current_dir(&root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        if let Some(s) = secret {
            child
                .stdin
                .take()
                .unwrap()
                .write_all(s.expose().as_bytes())
                .unwrap()
        }
        let r = child.wait_with_output().unwrap();
        assert!(r.status.success());
        jarvis_core::Secret::new(r.stdout)
    };
    assert_eq!(call(&["selftest"], None).expose(), b"{\"ok\":true}\n");
    call(&["memory", "add", "copper river"], None);
    assert!(
        String::from_utf8_lossy(call(&["memory", "search", "copper"], None).expose())
            .contains("copper river")
    );
    let pin = jarvis_core::Secret::new(String::from("314159"));
    call(&["pair"], Some(&pin));
    let value = jarvis_core::Secret::new(format!("{:x}", getrandom::u64().unwrap()));
    call(&["vault", "put", "box"], Some(&value));
    let result = call(&["vault", "get", "box", "--confirm"], Some(&pin));
    assert!(String::from_utf8_lossy(result.expose()).contains(value.expose()));
}
