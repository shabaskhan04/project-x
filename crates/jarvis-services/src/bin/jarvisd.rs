use jarvis_core::{Clock, Fs, System};
use jarvis_services::{Failure, Hint, ServiceManager, ServiceProc};

fn run() -> Result<(), Failure> {
    let platform = System::new(Default::default());
    let mut args = std::env::args_os().skip(1);
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("cluster")) {
        let mut args = std::env::args().skip(2);
        let mode = args.next().ok_or(Failure::Invalid)?;
        let addr = args
            .next()
            .and_then(|v| v.parse().ok())
            .ok_or(Failure::Invalid)?;
        return jarvis_services::cluster::daemon(&mode, addr).map_err(|_| Failure::Unavailable);
    }
    let config = args.next().ok_or(Failure::Invalid)?;
    let path = args.next().ok_or(Failure::Invalid)?;
    let bytes = platform
        .read(config.to_str().ok_or(Failure::Invalid)?)
        .map_err(|_| Failure::Invalid)?;
    let mut manager = ServiceManager::new(
        platform,
        std::str::from_utf8(&bytes).map_err(|_| Failure::Invalid)?,
    )?;
    let _ = manager.platform.protect();
    if let Some(arg) = args.next() {
        manager.hint(match arg.to_str() {
            Some("button") => Hint::Button,
            Some("voice") => Hint::VoiceNote,
            Some("transcript") => Hint::Transcript,
            Some("reply") => Hint::Reply,
            _ => return Err(Failure::Invalid),
        })?;
    }
    loop {
        manager.tick();
        manager
            .platform
            .heartbeat(path.to_str().ok_or(Failure::Invalid)?)?;
        manager.platform.sleep_ms(manager.poll_ms() as u64);
    }
}
fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}
