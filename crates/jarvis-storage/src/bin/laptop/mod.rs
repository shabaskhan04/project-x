use super::*;
use jarvis_storage::retrieval::{Embedder, HttpEmbedder};
use std::process::Command;

pub fn ingest(args: &[String]) -> Result<()> {
    let status = Command::new("python3")
        .args([
            "-I",
            "-c",
            include_str!("../../../../../ingestion/ingest.py"),
        ])
        .arg(std::env::current_exe().map_err(|_| Error::Unavailable)?)
        .args(args)
        .status()
        .map_err(|_| Error::Unavailable)?;
    if status.success() {
        Ok(())
    } else {
        Err(Error::Invalid)
    }
}
pub fn batch(args: &[String]) -> Result<()> {
    let [model, port] = args else {
        return Err(Error::Invalid);
    };
    let http = HttpEmbedder {
        net: &System::new(Default::default()),
        model,
        port: port.parse().map_err(|_| Error::Invalid)?,
    };
    let e: &dyn Embedder = if model == "fake384-v1" {
        &FakeEmbedder
    } else {
        &http
    };
    let mut data = Vec::new();
    io::stdin()
        .take(16777217)
        .read_to_end(&mut data)
        .map_err(|_| Error::Invalid)?;
    if data.len() > 16777216 {
        return Err(Error::TooLarge);
    }
    let texts: Vec<String> = serde_json::from_slice(&data).map_err(|_| Error::Invalid)?;
    if texts.len() > 128 {
        return Err(Error::TooLarge);
    }
    // Enforce the local vault boundary even for direct batch calls.
    let vault = if std::path::Path::new("jarvis.db")
        .try_exists()
        .map_err(|_| Error::Database)?
    {
        Some(Store::open("jarvis.db")?)
    } else {
        None
    };
    for t in texts {
        if let Some(db) = &vault {
            if db.contains_secret(&t)? || db.contains_secret(model)? {
                return Err(Error::Invalid);
            }
        }
        if model != "fake384-v1" {
            std::thread::sleep(std::time::Duration::from_millis(50))
        }
        let v = e.embed(&t)?;
        serde_json::to_writer(io::stdout(), &v).map_err(|_| Error::Unavailable)?;
        println!();
    }
    Ok(())
}
