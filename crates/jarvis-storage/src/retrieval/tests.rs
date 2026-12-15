use super::*;
use jarvis_core::{Clock, System};
#[test]
fn relative_week_ranges() -> Result<()> {
    let db = Store::open(":memory:")?;
    let day = 1_700_000_000i64.div_euclid(86400) * 86400;
    let cfg = Config {
        now: day + 3600,
        ..Default::default()
    };
    assert_eq!(
        db.analyze("notes from last week", &cfg)?.date_range,
        Some((day - 7 * 86400, day - 1))
    );
    assert_eq!(
        db.analyze("notes from this week", &cfg)?.date_range,
        Some((day - 6 * 86400, day + 86399))
    );
    assert_eq!(
        db.analyze("notes for next week", &cfg)?.date_range,
        Some((day + 86400, day + 7 * 86400 + 86399))
    );
    Ok(())
}
#[test]
fn needle() -> Result<()> {
    let db = Store::open(":memory:")?;
    db.0.execute_batch("begin")?;
    for i in 0..20000 {
        db.chunk(&format!("ordinary notes locker {i}"), i)?;
    }
    db.0.execute_batch("commit")?;
    for i in 0..500 {
        let aliases = ["cabinet", "gate", "desk"].map(|s| format!("{s} {i}"));
        db.vault(
            &format!("locker {i}"),
            &aliases.each_ref().map(String::as_str),
            &needle_value(i),
            0,
        )?;
    }
    let cfg = Config::default();
    for i in 0..500 {
        let v = needle_value(i);
        for n in ["locker", "cabinet", "gate", "desk"] {
            let a = db.retrieve(&format!("{n}! {i}"), &cfg, &FakeEmbedder)?;
            assert!(matches!(a,Answer::Value(x) if x.expose()==v.expose()));
        }
        let frag = std::str::from_utf8(&v.expose()[..10]).map_err(|_| Error::Invalid)?;
        assert!(
            matches!(db.retrieve(&format!("code starting {frag}"),&cfg,&FakeEmbedder)?,Answer::Labels(x) if x==[format!("locker {i}")])
        );
        for q in [format!("code lockre {i}"), format!("code locker {i} extra")] {
            assert!(!matches!(
                db.retrieve(&q, &cfg, &FakeEmbedder)?,
                Answer::Value(_)
            ));
        }
    }
    for i in 0..200 {
        assert!(matches!(
            db.retrieve(&format!("password missing {i}"), &cfg, &FakeEmbedder)?,
            Answer::Missing
        ));
    }
    Ok(())
}
fn needle_value(i: i32) -> Secret<Vec<u8>> {
    let h = hash(&i.to_le_bytes());
    Secret::new(
        match i % 3 {
            0 => format!("X7-{}", &h[..12]),
            1 => format!("X7-{} green meadow {}", &h[..10], &h[20..]),
            _ => format!("X7-{h}+="),
        }
        .into_bytes(),
    )
}
#[test]
fn routing() -> Result<()> {
    let mut db = Store::open(":memory:")?;
    db.fact("user", "birthday", "Monday", 1, 1.)?;
    db.chunk("orchid ZX-42", 86400)?;
    db.chunk("orchid ZX-42 old", 0)?;
    let mut c = Config::default();
    assert!(matches!(
        db.retrieve("my dob", &c, &FakeEmbedder)?,
        Answer::Fact(_)
    ));
    assert!(
        matches!(db.retrieve("orchid ZX-42 1970-01-02",&c,&FakeEmbedder)?,Answer::Chunks(h) if h.len()==1 && h[0].cosine.is_none())
    );
    assert!(matches!(
        db.retrieve("password orchid", &c, &FakeEmbedder)?,
        Answer::Missing
    ));
    db.vault("orchid", &[], &needle_value(1), 1)?;
    c.channel = Channel::Api;
    assert!(matches!(
        db.retrieve("orchid", &c, &FakeEmbedder)?,
        Answer::Denied
    ));
    Ok(())
}
#[test]
#[ignore = "release benchmark"]
fn scan() -> Result<()> {
    let db = Store::open(":memory:")?;
    let v = FakeEmbedder.embed("garden")?;
    db.0.execute("with recursive n(i) as (values(1) union all select i+1 from n where i<100000) insert into chunks(text,sha256,emb_model,emb,emb_scale) select 'garden',i,?, ?,1 from n",params![FakeEmbedder.model(),v])?;
    let timer = System::new(Default::default());
    let hits = db.dense(&QueryPlan::default(), &FakeEmbedder, "garden", None)?;
    println!("100k SQLite dense scan {} ms", timer.elapsed_ms());
    assert_eq!(hits.len(), 50);
    Ok(())
}

#[test]
fn batch_filters_and_tuning() -> Result<()> {
    let db = Store::open(":memory:")?;
    db.chunk("purple garden", 0)?;
    db.chunk("purple garden roses", 100)?;
    db.0.execute(
        "update chunks set people='alice',place='home',tags='flowers' where id=1",
        [],
    )?;
    db.vault("shed", &["tools"], &needle_value(5), 0)?;
    let job = BatchEmbedder(&FakeEmbedder);
    assert_eq!(job.step(&db)?, 3);
    assert_eq!(job.step(&db)?, 0);
    let mut c = Config::default();
    let a = db.retrieve(
        "person:alice place:home tag:flowers \"purple garden\"",
        &c,
        &FakeEmbedder,
    )?;
    assert!(matches!(a,Answer::Chunks(h) if h.len()==1 && h[0].ranks==[Some(1);3] && h[0].exact));
    let (f, d, b) = db.tune(
        br#"{"query":"purple","answerable":true}
{"query":"missing","answerable":false}"#,
        &FakeEmbedder,
    )?;
    db.thresholds(&mut c)?;
    assert_eq!((f, d, b), (1., c.dense, c.bm25));
    db.0.execute("insert into pack_entries(pack,title,body,source_note,version) values('first aid','emergency','help','test','1')",[])?;
    assert!(matches!(
        db.retrieve("emergency", &c, &FakeEmbedder)?,
        Answer::Pack(_)
    ));
    Ok(())
}

#[test]
fn reveal_and_integrity() -> Result<()> {
    let db = Store::open(":memory:")?;
    db.vault("home-router", &[], &needle_value(8), 0)?;
    let mut c = Config {
        channel: Channel::Telegram,
        ..Default::default()
    };
    let query = |c: &Config| db.retrieve("home-router", c, &FakeEmbedder);
    assert!(matches!(query(&c)?, Answer::Denied));
    c.pin_verified = true;
    c.delete_seconds = Some(60);
    assert!(matches!(query(&c)?, Answer::Value(_)));
    c.channel = Channel::Speech;
    assert!(matches!(query(&c)?, Answer::Denied));
    c.confirmed = true;
    db.0.execute("update vault set value_sha256=zeroblob(0)||'broken'", [])?;
    assert!(matches!(query(&c), Err(Error::Corrupt)));
    Ok(())
}

#[test]
fn http_and_vault_boundary() -> Result<()> {
    struct Local;
    impl jarvis_core::Net for Local {
        fn reachable(&self, _: std::net::SocketAddr) -> bool {
            true
        }
        fn embeddings(
            &self,
            _: u16,
            body: &[u8],
        ) -> std::result::Result<Vec<u8>, jarvis_core::Error> {
            let json: serde_json::Value =
                serde_json::from_slice(body).map_err(|_| jarvis_core::Error::Unavailable)?;
            assert!(json["input"] == "orchid" || json["input"] == "shed tools ");
            Ok(br#"{"data":[{"embedding":[3,4]}]}"#.to_vec())
        }
    }
    let db = Store::open(":memory:")?;
    db.vault("shed", &["tools"], &needle_value(3), 0)?;
    let e = HttpEmbedder {
        net: &Local,
        port: 8080,
        model: "test",
    };
    assert_eq!(e.embed("orchid")?, [76, 102]);
    BatchEmbedder(&e).step(&db)?;
    let c = Config::default();
    assert!(matches!(
        db.retrieve("password tools", &c, &e)?,
        Answer::Value(_)
    ));
    assert!(matches!(
        db.retrieve("password: AZ-98", &c, &e)?,
        Answer::Missing
    ));
    Ok(())
}

#[test]
fn security_fragment_authorization() -> Result<()> {
    let db = Store::open(":memory:")?;
    db.vault("locker", &[], &needle_value(1), 0)?;
    let value = needle_value(1);
    let frag = std::str::from_utf8(&value.expose()[..10]).unwrap();
    let c = Config {
        channel: Channel::Api,
        ..Default::default()
    };
    assert!(matches!(
        db.retrieve(&format!("code starting {frag}"), &c, &FakeEmbedder)?,
        Answer::Denied
    ));
    Ok(())
}

#[test]
fn security_embedding() -> Result<()> {
    struct Guard;
    impl Embedder for Guard {
        fn model(&self) -> &str {
            "guard"
        }
        fn embed(&self, s: &str) -> Result<Vec<u8>> {
            assert!(!s.contains("privateneedle"));
            Ok(vec![1])
        }
    }
    let db = Store::open(":memory:")?;
    db.chunk("old privateneedle", 0)?;
    db.vault("locker", &[], &Secret::new(b"privateneedle".to_vec()), 0)?;
    BatchEmbedder(&Guard).step(&db)?;
    db.retrieve("privateneedle", &Config::default(), &Guard)?;
    db.retrieve("PRIVATENEEDLE", &Config::default(), &Guard)?;
    Ok(())
}
