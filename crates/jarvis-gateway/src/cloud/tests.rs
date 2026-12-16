use super::*;
use std::{
    cell::RefCell,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    thread,
};
#[derive(Default)]
struct Time(RefCell<Vec<u64>>);
impl Clock for Time {
    fn unix_seconds(&self) -> Option<i64> {
        Some(100)
    }
    fn elapsed_ms(&self) -> u128 {
        self.0.borrow().iter().sum::<u64>() as u128
    }
    fn sleep_ms(&self, n: u64) {
        self.0.borrow_mut().push(n)
    }
}
struct Probe(bool);
impl Reachability for Probe {
    fn check(&self, _: &str) -> bool {
        self.0
    }
}
fn online() -> Monitor {
    let mut m = Monitor::default();
    let urls = ["https://a", "https://b"];
    assert_eq!(m.poll(&Probe(true), urls), None);
    assert_eq!(m.poll(&Probe(true), urls), Some(Event::Online));
    assert_eq!(m.poll(&Probe(false), urls), None);
    assert!(m.is_online());
    m
}
fn server(responses: Vec<(u16, Value)>) -> (Http, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let task = thread::spawn(move || {
        for (status, response) in responses {
            listener.set_nonblocking(true).unwrap();
            let mut stream = (0..500)
                .find_map(|_| {
                    if let Ok((s, _)) = listener.accept() {
                        return Some(s);
                    }
                    thread::sleep(Duration::from_millis(10));
                    None
                })
                .unwrap();
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = BufReader::new(&stream);
            let mut size = 0;
            for line in Read::by_ref(&mut reader).lines() {
                let line = line.unwrap().to_lowercase();
                if line.is_empty() {
                    break;
                }
                if let Some(n) = line.strip_prefix("content-length: ") {
                    size = n.parse().unwrap()
                }
            }
            let mut bytes = vec![0; size];
            reader.read_exact(&mut bytes).unwrap();
            let body = String::from_utf8(bytes).unwrap();
            assert!(
                !body.contains(canary().expose())
                    && !body.contains("privateword")
                    && !body.contains("123456")
                    && !body.contains("sk-hidden")
            );
            if status == 0 {
                continue;
            }
            let data = response.to_string();
            write!(stream,"HTTP/1.1 {status} Response\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",data.len()).unwrap();
        }
    });
    (
        Http {
            url,
            key: Secret::new("dummy".into()),
            model: "test".into(),
            api: Api::OpenAi,
        },
        task,
    )
}
fn canary() -> Secret<String> {
    Secret::new("JARVIS_CANARY_SECRET_7f3a91".into())
}
fn worker(http: Http) -> Worker<Http> {
    Worker::new(
        http,
        Config {
            provider: "test".into(),
            policy: Policy::Always,
            private: vec!["privateword".into()],
            daily_tokens: 100000,
            daily_micros: 30,
            max_call_micros: 10,
            timeout_ms: 2000,
        },
    )
}
fn answer(s: &str) -> Value {
    json!({"choices":[{"message":{"content":s}}]})
}
#[test]
fn drain_and_redact() {
    let db = Store::open(":memory:").unwrap();
    db.queue_question("privateword 123456 sk-hidden", 1)
        .unwrap();
    db.queue_question("privateword 123456 sk-hidden", 1)
        .unwrap();
    let (http, t) = server(vec![(429, Value::Null), (200, answer("[MASK_0]"))]);
    let mut w = worker(http);
    let clock = Time::default();
    db.set_cloud(true).unwrap();
    assert!(w.tick(&db, &clock, &Monitor::default()).unwrap().is_none());
    db.set_cloud(false).unwrap();
    assert!(w.tick(&db, &clock, &online()).unwrap().is_none());
    db.set_cloud(true).unwrap();
    assert!(w.tick(&db, &clock, &online()).unwrap().is_some());
    assert!(w.tick(&db, &clock, &online()).unwrap().is_none());
    assert_eq!(clock.0.borrow().len(), 1);
    assert!(clock.elapsed_ms() >= 100);
    assert!(db
        .cloud_result(1)
        .unwrap()
        .is_some_and(|s| s == "privateword"));
    t.join().unwrap();
}
#[test]
fn lost_response_and_late_vault() {
    let db = Store::open(":memory:").unwrap();
    db.queue_question(canary().expose(), 1).unwrap();
    db.put_item(
        "test",
        &Secret::new(canary().expose().as_bytes().to_vec()),
        2,
    )
    .unwrap();
    db.queue_question("public", 3).unwrap();
    let (http, t) = server(vec![(0, Value::Null)]);
    let mut w = worker(http);
    db.set_cloud(true).unwrap();
    for _ in 0..3 {
        w.tick(&db, &Time::default(), &online()).unwrap();
    }
    let rows = db.listing(jarvis_storage::Listing::Jobs).unwrap();
    assert!(rows[0].ends_with("failed") && rows[1].ends_with("unknown"));
    t.join().unwrap();
}
#[test]
fn breaker_and_cap() {
    let db = Store::open(":memory:").unwrap();
    let (http, t) = server(vec![(429, Value::Null); 3]);
    let mut w = worker(http);
    db.set_cloud(true).unwrap();
    let c = Time::default();
    db.queue_question("task", 1).unwrap();
    w.tick(&db, &c, &online()).unwrap();
    assert_eq!(c.0.borrow().len(), 2);
    assert!(w.blocked_until > c.elapsed_ms());
    let health = db.provider_health().unwrap().unwrap();
    assert_eq!(health.state, "quota");
    assert_eq!(health.quota_hits, 1);
    assert!(health.retry_at.is_some());
    t.join().unwrap();
    assert!(!db.reserve_cloud(0, 1, 1, 100000, 30).unwrap());
    assert!(!db.reserve_cloud(1, 2, 1, 1, 30).unwrap());
}
#[test]
fn quota_cooldown_survives_restart() {
    struct Restart(std::cell::RefCell<(i64, u128)>);
    impl Clock for Restart {
        fn unix_seconds(&self) -> Option<i64> {
            Some(self.0.borrow().0)
        }
        fn elapsed_ms(&self) -> u128 {
            self.0.borrow().1
        }
        fn sleep_ms(&self, n: u64) {
            self.0.borrow_mut().1 += u128::from(n);
        }
    }
    let db = Store::open(":memory:").unwrap();
    db.set_cloud(true).unwrap();
    db.queue_question("task", 1).unwrap();
    db.record_provider_health("test", "quota", "rate limit", 1100, Some(1300), true)
        .unwrap();
    let (http, t) = server(vec![(200, answer("done"))]);
    let mut w = worker(http);
    let c = Restart(std::cell::RefCell::new((1100, 0)));
    assert!(w.tick(&db, &c, &online()).unwrap().is_none());
    assert_eq!(w.blocked_until, 200_000);
    assert_eq!(db.listing(jarvis_storage::Listing::Jobs).unwrap().len(), 1);
    c.0.borrow_mut().0 = 1301;
    c.0.borrow_mut().1 = 200_001;
    assert!(w.tick(&db, &c, &online()).unwrap().is_some());
    t.join().unwrap();
    assert_eq!(db.provider_health().unwrap().unwrap().state, "ok");
}
#[test]
fn confinement() {
    let mut dir = Directory::default();
    for path in ["../db", "/etc/passwd", "link/target", "..", "a\\b"] {
        assert!(dir
            .tool("write_file", &json!({"path":path,"text":"x"}))
            .is_err());
    }
    for cmd in ["ln -s / link", "cat ../db", "sh", "wc;id"] {
        assert!(dir.tool("run", &json!({"command":cmd})).is_err());
    }
    assert!(dir.tool("read_file", &json!({"path":"link"})).is_err());
}
#[test]
fn approved_agent() {
    let db = Store::open(":memory:").unwrap();
    db.job("unique", "agent", "write hello", 1).unwrap();
    let (mut http, t) = server(vec![
        (
            200,
            json!({"content":[{"type":"tool_use","name":"write_file","input":{"path":"hello","text":"hello"}}]}),
        ),
        (200, json!({"content":[{"type":"text","text":"ready"}]})),
    ]);
    http.api = Api::Anthropic;
    let mut w = worker(http);
    db.set_cloud(true).unwrap();
    w.config.policy = Policy::Ask;
    let c = Time::default();
    assert!(w.tick(&db, &c, &online()).unwrap().is_none());
    db.approve_cloud(1).unwrap();
    w.tick(&db, &c, &online()).unwrap();
    t.join().unwrap();
    assert!(db
        .cloud_result(1)
        .unwrap()
        .is_some_and(|s| s.contains("+++ hello")
            && s.contains("write_file")
            && s.contains("ready")));
    assert!(db.cloud_control().unwrap().1.is_none());
}
#[test]
fn read_only_and_limits() {
    let mut runner = AgentRunner::default();
    runner.mount("public").unwrap();
    assert!(runner
        .dir
        .tool("write_file", &json!({"path":"chunk0","text":"no"}))
        .is_err());
    assert!(runner
        .dir
        .tool("read_file", &json!({"path":"chunk0"}))
        .is_ok_and(|s| s == "public"));
    assert!(runner
        .dir
        .tool("write_file", &json!({"path":"big","text":"x".repeat(2049)}))
        .is_err());
    let mut calls = 0;
    assert!(runner
        .run("task", |_| {
            calls += 1;
            Ok(Reply::Tool("list_dir".into(), json!({})))
        })
        .is_err());
    assert_eq!(calls, 6);
    let mut monitor = online();
    assert_eq!(
        monitor.poll(&Probe(false), ["a", "b"]),
        Some(Event::Offline)
    );
    assert!(!monitor.is_online());
}
#[test]
fn direct_answer_uses_cloud_safely() {
    let db = Store::open(":memory:").unwrap();
    db.set_cloud(true).unwrap();
    let (http, t) = server(vec![(200, answer("[MASK_0]"))]);
    let mut w = worker(http);
    let c = Time::default();
    let reply = w.respond(&db, &c, "hi 123456").unwrap();
    assert_eq!(reply, "123456");
    assert_eq!(db.provider_health().unwrap().unwrap().state, "ok");
    assert!(db
        .listing(jarvis_storage::Listing::Jobs)
        .unwrap()
        .is_empty());
    t.join().unwrap();
}
#[test]
fn direct_answer_respects_switch_policy_and_health() {
    let db = Store::open(":memory:").unwrap();
    let (http, t) = server(vec![]);
    let mut w = worker(http);
    let c = Time::default();
    assert!(matches!(w.respond(&db, &c, "hi"), Err(Failure::Paused)));
    db.set_cloud(true).unwrap();
    w.config.policy = Policy::Ask;
    assert!(matches!(w.respond(&db, &c, "hi"), Err(Failure::Paused)));
    t.join().unwrap();
    let (http, t) = server(vec![(500, Value::Null)]);
    let mut w = worker(http);
    assert!(matches!(w.respond(&db, &c, "hi"), Err(Failure::Unknown)));
    assert_eq!(db.provider_health().unwrap().unwrap().state, "degraded");
    t.join().unwrap();
}
#[test]
fn masks() {
    let mut m = Masks::default();
    let input = "OTP 555555 card 4111-1111-1111-1111 ID AB1234XY Bearer abcdef private phrase";
    let masked = m.redact(input, &["private phrase".into()]).unwrap();
    assert!(!["555555", "4111", "AB1234XY", "abcdef", "private phrase"]
        .iter()
        .any(|s| masked.contains(s)));
    assert!(m.restore(&masked).is_ok_and(|s| s == input));
    assert!(m.restore("[MASK_999]").is_err());
}

#[test]
fn decoded_tool_secret_stops_before_followup() {
    let db = Store::open(":memory:").unwrap();
    db.put_item("test", &Secret::new(b"hidden\"value".to_vec()), 1)
        .unwrap();
    db.job("unique", "agent", "write hello", 1).unwrap();
    db.set_cloud(true).unwrap();
    let (mut http, t) = server(vec![(
        200,
        json!({"content":[{"type":"tool_use","name":"write_file","input":{"path":"hello","text":"hidden\"value"}}]}),
    )]);
    http.api = Api::Anthropic;
    worker(http).tick(&db, &Time::default(), &online()).unwrap();
    t.join().unwrap();
    assert!(db.listing(jarvis_storage::Listing::Jobs).unwrap()[0].ends_with("failed"));
}
