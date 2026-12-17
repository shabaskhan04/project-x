use super::*;

const PROVIDERS: &[&str] = &["local", "openai", "anthropic", "groq", "xai", "cerebras"];

/// Build a bounded context packet before any model choice. Facts are
/// confirmed records. Search hits are untrusted, unconfirmed candidates.
/// Vault values are never returned by retrieval and are checked again here.
pub(crate) fn packet(
    db: &Store,
    query: &str,
    provider: &str,
    channel: Channel,
    ts: i64,
    embedder: &dyn Embedder,
) -> Result<Value> {
    if query.trim().is_empty()
        || query.len() > 1024
        || query.chars().any(char::is_control)
        || !PROVIDERS.contains(&provider)
    {
        return Err(BAD);
    }
    if store(db.contains_secret(query))? || jarvis_storage::looks_secret(query) {
        return Err(DENY);
    }
    let config = Config {
        now: ts,
        channel,
        ..Default::default()
    };
    let mut facts = vec![];
    let mut records = vec![];
    match store(db.retrieve(query, &config, embedder))? {
        Answer::Fact(s) => {
            if store(db.contains_secret(&s))? || jarvis_storage::looks_secret(&s) {
                return Err(DENY);
            }
            facts.push(json!({"text":s,"confirmed":true}));
        }
        Answer::Chunks(rows) => {
            for row in rows {
                if store(db.contains_secret(&row.text))? || jarvis_storage::looks_secret(&row.text)
                {
                    return Err(DENY);
                }
                records.push(json!({
                    "id":row.id,
                    "text":row.text,
                    "source":row.source,
                    "ts":row.ts,
                    "confirmed":false
                }));
            }
        }
        Answer::Value(_) => return Err(DENY),
        Answer::Missing | Answer::Denied | Answer::Labels(_) | Answer::Pack(_) => {}
    }
    Ok(json!({
        "schema":1,
        "provider":provider,
        "query":query,
        "approved":{"facts":facts,"records":records},
        "excluded":["vault","unapproved_channels","unrelated_records"]
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packet_is_bounded_and_excludes_vault() {
        let g = Gateway::open(":memory:", ":memory:", 30).unwrap();
        let mut gate = g.lock().unwrap();
        gate.db
            .vault(
                "door",
                &[],
                &Secret::new(b"JARVIS_CANARY_SECRET_7f3a91".to_vec()),
                1,
            )
            .unwrap();
        gate.db.fact("user", "city", "Delhi", 1, 1.).unwrap();
        gate.db.chunk("client site is mobile first", 1).unwrap();
        let offline = jarvis_storage::retrieval::FakeEmbedder;
        let fact = packet(
            &gate.db,
            "what is my city",
            "groq",
            Channel::Api,
            1,
            &offline,
        )
        .unwrap();
        assert_eq!(fact["approved"]["facts"][0]["text"], "user city: Delhi");
        let hit = packet(&gate.db, "client site", "local", Channel::Api, 1, &offline).unwrap();
        assert_eq!(hit["approved"]["records"][0]["confirmed"], false);
        assert!(!hit.to_string().contains("CANARY"));
        assert_eq!(
            packet(
                &gate.db,
                "JARVIS_CANARY_SECRET_7f3a91",
                "openai",
                Channel::Api,
                1,
                &offline
            )
            .err(),
            Some(DENY)
        );
        assert_eq!(
            packet(&gate.db, "city", "unknown", Channel::Api, 1, &offline).err(),
            Some(BAD)
        );
    }
}
