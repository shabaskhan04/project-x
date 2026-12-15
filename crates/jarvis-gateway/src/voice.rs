use super::*;
use jarvis_voice::{self as audio, Error::Unavailable, Local, Transcript};

enum Answer {
    Text(String),
    Private(Secret<Vec<u8>>),
}
#[derive(Default)]
struct Session {
    pending: Option<(Secret<String>, u128)>,
}
impl Session {
    fn answer(&mut self, g: &mut Gateway, t: Transcript, local: bool, now: u128) -> Result<Answer> {
        let pending = self.pending.take();
        let s = t.text.expose().to_ascii_lowercase();
        let mut command = s.trim();
        let mut approved = false;
        if let Some((ref prior, deadline)) = pending {
            if local && now < deadline && t.confident && command == "yes confirm" {
                command = prior.expose();
                approved = true;
            }
        }
        let fixed = |s: &str| Ok(Answer::Text(s.into()));
        if command.chars().any(char::is_control) || store(g.db.contains_secret(command))? {
            return fixed("I don't have that.");
        }
        let vault = command.strip_prefix("vault get ");
        let cancel = ["cancel reminder ", "cancel schedule "]
            .iter()
            .any(|prefix| {
                command
                    .strip_prefix(prefix)
                    .is_some_and(|s| s.parse::<u32>().is_ok())
            });
        if !matches!(
            command,
            "help" | "status" | "jobs" | "nodes" | "list reminders" | "list schedules"
        ) && !cancel
            && vault.is_none()
        {
            return fixed("Please use a supported voice command.");
        }
        if !approved && (cancel || vault.is_some() || !t.confident) {
            if !local {
                return fixed("Please confirm on the device.");
            }
            self.pending = Some((Secret::new(command.to_owned()), now + 20000));
            return fixed(&if vault.is_some() {
                "Did you say read a vault item aloud? Say yes confirm.".into()
            } else {
                format!("Did you say {command}? Say yes confirm.")
            });
        }
        if let Some(label) = vault {
            return match store(g.db.lookup(label))? {
                Some(value) => Ok(Answer::Private(value)),
                None => fixed("I don't have that."),
            };
        }
        let ctx = Context {
            config: Config {
                channel: Channel::Speech,
                confirmed: true,
                ..Default::default()
            },
            ..Default::default()
        };
        match store(g.brain.handle(command, ctx))? {
            Reply::Text(s) => Ok(Answer::Text(s)),
            _ => Err(DENY),
        }
    }
}
pub(super) fn start(g: Shared) {
    let (Ok(device), Ok(model)) = (
        std::env::var("JARVIS_INPUT"),
        std::env::var("WHISPER_MODEL"),
    ) else {
        return;
    };
    let key = std::env::var("JARVIS_KEY")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(114);
    let mic = match std::env::var("JARVIS_MIC").as_deref() {
        Ok("termux") => audio::Mic::Termux,
        Ok("tinycap") => audio::Mic::Tiny,
        _ => return,
    };
    let tap = std::env::var("JARVIS_BUTTON").as_deref() == Ok("tap");
    let _ = std::thread::Builder::new().spawn(move || {
        let clock = system();
        let mut session = Session::default();
        let mut engine = Local::new(model);
        let _ = audio::buttons(&device, key, tap, mic, move |pcm, proc| {
            engine.proc = proc;
            if engine
                .pipeline(&pcm, |e, t| {
                    let answer = {
                        let mut gate = g.lock().map_err(|_| Unavailable)?;
                        session
                            .answer(&mut gate, t, true, clock.elapsed_ms())
                            .map_err(|_| Unavailable)?
                    };
                    match answer {
                        Answer::Text(s) => audio::stream(e, e, &s),
                        Answer::Private(v) => {
                            let text = std::str::from_utf8(v.expose()).map_err(|_| Unavailable)?;
                            if text.len() > 256 || text.chars().any(char::is_control) {
                                return Err(Unavailable);
                            }
                            let sound = Secret::new(e.espeak(text)?);
                            e.private_play(sound.expose())
                        }
                    }
                })
                .is_err()
            {
                session.pending = None;
            }
        });
    });
}
pub(super) fn remote(
    g: &Shared,
    pcm: &[u8],
    model: String,
    spoken: bool,
) -> audio::Result<(String, Option<Vec<u8>>)> {
    use audio::Tts;
    Local::new(model).pipeline(pcm, |e, t| {
        let mut gate = g.lock().map_err(|_| Unavailable)?;
        let Answer::Text(s) = Session::default()
            .answer(&mut gate, t, false, 0)
            .map_err(|_| Unavailable)?
        else {
            return Err(Unavailable);
        };
        if store(gate.db.contains_secret(&s)).map_err(|_| Unavailable)? {
            return Err(Unavailable);
        }
        drop(gate);
        let note = if spoken {
            e.speak(&s).and_then(|p| audio::encode(&p)).ok()
        } else {
            None
        };
        Ok((s, note))
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_confirmation() {
        let g = Gateway::open(":memory:", ":memory:", 30).unwrap();
        let mut gate = g.lock().unwrap();
        gate.db
            .vault(
                "home",
                &[],
                &Secret::new(b"JARVIS_CANARY_SECRET_7f3a91".to_vec()),
                1,
            )
            .unwrap();
        let mut session = Session::default();
        let mut ask = |s: &str, local, now| {
            session
                .answer(
                    &mut gate,
                    Transcript {
                        text: Secret::new(s.into()),
                        confident: true,
                    },
                    local,
                    now,
                )
                .unwrap()
        };
        for (s, l, n) in [
            ("vault get home", false, 0),
            ("yes confirm", true, 1),
            ("vault get home", true, 2),
            ("yes confirm", true, 20003),
            ("vault get home", true, 20004),
        ] {
            let Answer::Text(t) = ask(s, l, n) else {
                panic!()
            };
            assert!(!t.contains("CANARY"))
        }
        assert!(matches!(
            ask("yes confirm", true, 20005),
            Answer::Private(_)
        ));
        assert!(matches!(ask("yes confirm", true, 20006), Answer::Text(_)));
    }
}
