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
    fn answer(
        &mut self,
        g: &mut Gateway,
        t: Transcript,
        local: bool,
        now: u128,
        channel_name: &str,
        reply_to: Option<&str>,
    ) -> Result<Answer> {
        let pending = self.pending.take();
        let raw = t.text.expose();
        if raw.chars().any(char::is_control)
            || store(g.db.contains_secret(raw))?
            || jarvis_storage::looks_secret(raw)
        {
            return Ok(Answer::Text("I don't have that.".into()));
        }
        let s = raw.to_ascii_lowercase();
        let mut command = s.trim().to_string();
        let mut approved = false;
        if let Some((ref prior, deadline)) = pending {
            if local && now < deadline && t.confident && command == "yes confirm" {
                command = prior.expose().clone();
                approved = true;
            }
        }
        let fixed = |s: &str| Ok(Answer::Text(s.into()));
        if command.chars().any(char::is_control)
            || store(g.db.contains_secret(&command))?
            || jarvis_storage::looks_secret(&command)
        {
            return fixed("I don't have that.");
        }
        let lower = command.to_ascii_lowercase();
        let command = lower.as_str();
        let sensitive = command.starts_with("vault ")
            || command.starts_with("forget ")
            || command.starts_with("cancel ")
            || command.starts_with("delete ")
            || command.starts_with("purge")
            || command.starts_with("admin ")
            || command.starts_with("provider ")
            || command.starts_with("settings")
            || command == "cloud on"
            || command == "cloud off"
            || command.starts_with("emergency ");
        let vault = command.strip_prefix("vault get ");
        if !t.confident {
            if !local {
                return fixed("I am not sure what you said. Please send it as text.");
            }
            self.pending = Some((Secret::new(command.to_owned()), now + 20000));
            return fixed(&format!("Did you say {command}? Say yes confirm."));
        }
        if !approved && sensitive {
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
        // Arbitrary non-sensitive speech shares the one turn pipeline with
        // CLI, Telegram and HTTP. The confirmed flag only unlocks speech.
        let ts = g.platform.unix_seconds().ok_or(DOWN)?;
        let (_, turn) = g.task_turn_confirmed(
            command,
            Channel::Speech,
            channel_name,
            "chat",
            ts,
            true,
            reply_to,
        )?;
        let mut reply = turn.reply;
        if local {
            if let Some((_, queued)) = store(g.db.pending_voice_result(ts))? {
                reply = format!("Queued answer: {queued} {reply}");
            }
        }
        Ok(Answer::Text(reply))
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
                        let mut gate = g.session().map_err(|_| Unavailable)?;
                        session
                            .answer(&mut gate, t, true, clock.elapsed_ms(), "button", None)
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
    reply_to: Option<String>,
) -> audio::Result<(String, Option<Vec<u8>>)> {
    use audio::Tts;
    Local::new(model).pipeline(pcm, |e, t| {
        let mut gate = g.session().map_err(|_| Unavailable)?;
        let Answer::Text(s) = Session::default()
            .answer(&mut gate, t, false, 0, "telegram", reply_to.as_deref())
            .map_err(|_| Unavailable)?
        else {
            return Err(Unavailable);
        };
        if store(gate.db.contains_secret(&s)).map_err(|_| Unavailable)?
            || jarvis_storage::looks_secret(&s)
        {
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
                    "button",
                    None,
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
