use super::{scheduler::*, time::*, *};
use jarvis_core::Fake;
use std::collections::HashSet;

fn ts(s: &str) -> i64 {
    s.parse::<jiff::Timestamp>().unwrap().as_second()
}

#[test]
fn phrases() -> Result<()> {
    let c = Fake {
        wall: ts("2025-01-06T00:00Z"),
        ..Default::default()
    };
    let zone = timezone(Some("UTC"), &c);
    for (day, d) in [
        ("today", 0),
        ("tomorrow", 1),
        ("Wednesday", 2),
        ("next Monday", 7),
    ] {
        for h in 1..24 {
            for m in [0, 1, 30, 59] {
                let p = parse(&format!("{day} at {h}:{m:02}"), &c, &zone)?;
                assert_eq!(p.due, c.wall + d * 86400 + h * 3600 + m * 60);
                assert!(p.cron.is_none());
            }
        }
    }
    for (phrase, delta, cron) in [
        ("at 6pm", 64800, None),
        ("noon", 43200, None),
        ("tomorrow", 118800, None),
        ("in 2 minutes", 120, None),
        ("in 3 hours", 10800, None),
        ("in 1 week", 604800, None),
        ("every weekday at 9", 32400, Some("0 9 * * 1-5")),
        ("first of the month", 26 * 86400 + 32400, Some("0 9 1 * *")),
        ("every Tuesday at 12 am", 86400, Some("0 0 * * 2")),
    ] {
        let p = parse(phrase, &c, &zone)?;
        assert_eq!((p.due, p.cron.as_deref()), (c.wall + delta, cron));
    }
    for bad in [
        "",
        "in 0 days",
        "at 24",
        "tomorrow at 13pm",
        "today at 00:00",
        "in 999999999999999999 weeks",
        "at 1:60",
        "next nonsense",
    ] {
        assert!(parse(bad, &c, &zone).is_err());
    }
    Ok(())
}

#[test]
fn zones_and_cron() -> Result<()> {
    let c = Fake {
        timezone: Some("America/New_York".into()),
        wall: ts("2025-03-09T05:00Z"),
        ..Default::default()
    };
    let z = timezone(Some("bad"), &c);
    assert!(parse("today at 2:30", &c, &z).is_err());
    for (expr, start, end) in [
        ("30 2 * * *", "2025-03-09T05:00Z", "2025-03-10T06:30Z"),
        ("30 1 * * *", "2025-11-02T04:00Z", "2025-11-02T05:30Z"),
        ("30 1 * * *", "2025-11-02T05:30Z", "2025-11-03T06:30Z"),
        (
            "*/15 9-12 * 1,3 1-5",
            "2025-01-06T14:01Z",
            "2025-01-06T14:15Z",
        ),
    ] {
        assert_eq!(next_run(expr, ts(start), &z)?, ts(end));
    }
    for e in [
        "* * *",
        "*/0 * * * *",
        "60 * * * *",
        "0 0 31 2 *",
        "0 0 * * 7-1",
    ] {
        assert!(next_run(e, c.wall, &z).is_err());
    }
    Ok(())
}

#[derive(Default)]
struct Sink {
    offline: bool,
    seen: HashSet<String>,
    events: Vec<String>,
    calls: usize,
}
impl Delivery for Sink {
    fn online(&self) -> bool {
        !self.offline
    }
    fn send(&mut self, key: &str, channel: &str, body: &str) -> bool {
        self.calls += 1;
        if self.seen.insert(key.into()) {
            self.events.push(format!("{channel} {body}"));
        }
        channel != "telegram" || self.calls > 6
    }
}
#[test]
fn restart_jump_retry() -> Result<()> {
    let path = std::env::temp_dir().join(format!("stage03-{}.sqlite", std::process::id()));
    let open = || Store::open(path.to_str().unwrap());
    let mut c = Fake {
        wall: 100,
        ..Default::default()
    };
    let mut sink = Sink::default();
    {
        let mut db = open()?;
        db.reminder("later", 90)?;
        db.schedule("early", "* * * * *", "UTC", 60)?;
        db.tick(&c, &mut sink, true, true)?;
        assert_eq!(sink.events.len(), 6);
        assert_eq!(sink.events[0], "notification [missed] early");
        assert_eq!(sink.events[3], "notification [missed] later");
    }
    {
        let mut db = open()?;
        c.wall = 10;
        db.tick(&c, &mut sink, true, true)?;
        assert_eq!(sink.calls, 6);
        c.wall = 110;
        db.tick(&c, &mut sink, false, true)?;
        assert_eq!((sink.calls, sink.events.len()), (8, 6));
        c.wall = 180;
        db.tick(&c, &mut sink, false, false)?;
        db.tick(&c, &mut sink, false, false)?;
        assert_eq!((sink.calls, sink.events.len()), (12, 10));
    }
    std::fs::remove_file(path).unwrap();
    Ok(())
}

#[test]
fn scheduler_rechecks_wall_after_monotonic_wait() -> Result<()> {
    use std::cell::Cell;
    struct Jump(Cell<usize>);
    impl jarvis_core::Clock for Jump {
        fn unix_seconds(&self) -> Option<i64> {
            Some([100, 190, 150, 200][self.0.get()])
        }
        fn elapsed_ms(&self) -> u128 {
            [0, 30000, 40000, 70000][self.0.get()]
        }
        fn sleep_ms(&self, ms: u64) {
            let i = self.0.get();
            assert_eq!(ms, [30000, 10000, 30000, 30000][i]);
            self.0.set(i + 1);
        }
    }
    let clock = Jump(Cell::new(0));
    let mut db = Store::open(":memory:")?;
    db.reminder("wake", 200)?;
    let mut sink = Sink {
        offline: true,
        ..Default::default()
    };
    db.run_scheduler(&clock, &mut sink, false, || clock.0.get() < 4)?;
    assert_eq!(sink.events, ["notification wake"]);
    Ok(())
}

#[test]
fn security_pending_delivery() -> Result<()> {
    let mut db = Store::open(":memory:")?;
    db.enqueue("old", "notification", "privateneedle")?;
    db.reminder("privateneedle", 1)?;
    db.vault("locker", &[], &Secret::new(b"privateneedle".to_vec()), 0)?;
    let mut sink = Sink::default();
    db.tick(
        &Fake {
            wall: 2,
            ..Default::default()
        },
        &mut sink,
        false,
        true,
    )?;
    assert_eq!(sink.calls, 0);
    Ok(())
}
