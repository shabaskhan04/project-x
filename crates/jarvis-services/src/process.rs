use super::*;
use std::process::{Command, Stdio};
pub trait ServiceProc: Sized + Proc + Clock + Fs {
    fn exists(&self, path: &str) -> bool {
        std::path::Path::new(path).is_file()
    }
    fn launch(&self, s: &Spec) -> Result<Child, Failure> {
        let mut cmd = Command::new(&s.command);
        cmd.args(&s.args)
            .env_remove("LLAMA_ARG_MLOCK")
            .env_remove("LLAMA_ARG_NO_MMAP")
            .env("OMP_NUM_THREADS", governor::threads(self).to_string())
            .envs(&s.env)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if s.command.ends_with("llama-server") {
            cmd.arg("--mmap");
            if !s
                .args
                .iter()
                .any(|a| a == "-t" || a.starts_with("--threads"))
            {
                cmd.args(["--threads", &governor::threads(self).to_string()]);
            }
        }
        // A supervisor crash must not leave model servers behind.
        use std::os::unix::process::CommandExt;
        let parent = std::process::id();
        unsafe {
            cmd.pre_exec(move || {
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0
                    || libc::getppid() as u32 != parent
                {
                    return Err(std::io::Error::from_raw_os_error(libc::ECHILD));
                }
                Ok(())
            });
        }
        let child = cmd.spawn().map_err(|_| Failure::Unavailable)?;
        if unsafe { libc::geteuid() } == 0 {
            let pid = child.id();
            let _ = std::fs::write(
                format!("/proc/{pid}/oom_score_adj"),
                s.oom_score_adj.to_string(),
            );
            if s.affinity != 0 {
                unsafe {
                    let mut set: libc::cpu_set_t = std::mem::zeroed();
                    for i in 0..64 {
                        if s.affinity & (1 << i) != 0 {
                            libc::CPU_SET(i, &mut set)
                        }
                    }
                    libc::sched_setaffinity(pid as i32, std::mem::size_of_val(&set), &set);
                }
            }
        }
        Ok(child)
    }
    fn stop(&self, mut child: Child) {
        if matches!(child.try_wait(), Ok(None)) {
            unsafe {
                libc::kill(child.id() as i32, libc::SIGTERM);
            }
            for _ in 0..10 {
                self.sleep_ms(50);
                if matches!(child.try_wait(), Ok(Some(_))) {
                    return;
                }
            }
            let _ = child.kill();
        }
        let _ = child.wait();
    }
    fn protect(&self) -> bool {
        (unsafe { libc::geteuid() == 0 })
            && std::fs::write("/proc/self/oom_score_adj", "-900").is_ok()
    }
    fn heartbeat(&self, path: &str) -> Result<(), Failure> {
        std::fs::write(path, self.elapsed_ms().to_string()).map_err(|_| Failure::Unavailable)
    }
}
impl ServiceProc for System {}
