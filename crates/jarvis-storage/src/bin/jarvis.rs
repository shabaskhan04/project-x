#[cfg(not(target_os = "android"))]
mod laptop;
use jarvis_core::{Fs, System};
use jarvis_storage::retrieval::{locomo, FakeEmbedder};
use jarvis_storage::{Error, Result, Store, MAX_ARCHIVE};
use std::io::{self, Read, Write};

fn main() -> Result<()> {
    System::protect_process().map_err(|_| Error::Unavailable)?;
    let args: Vec<_> = std::env::args().skip(1).take(1026).collect();
    if args.len() > 1025 {
        return Err(Error::TooLarge);
    }
    #[cfg(not(target_os = "android"))]
    match args.first().map(String::as_str) {
        Some("ingest") => return laptop::ingest(&args[1..]),
        Some("bundle-embed") => return laptop::batch(&args[1..]),
        _ => {}
    }
    let args = args.iter().map(String::as_str).collect::<Vec<_>>();
    let mut db = Store::open(if args.as_slice() == ["eval", "locomo"] {
        ":memory:"
    } else {
        "jarvis.db"
    })?;
    match args.as_slice() {
        ["import", path] => {
            println!("Imported {} chunks", db.import_bundle(path)?);
            Ok(())
        }
        ["eval", "locomo"] => {
            let mut input = vec![];
            std::io::stdin()
                .take(MAX_ARCHIVE as u64 + 1)
                .read_to_end(&mut input)
                .map_err(|_| Error::Invalid)?;
            let mut passed = true;
            for ((category, [sum, n]), floor) in
                ["multi-hop", "temporal", "open-domain", "single-hop"]
                    .into_iter()
                    .zip(locomo(&input)?)
                    .zip([0.11428527, 0.48169263, 0.12957510, 0.43034879])
            {
                let recall = sum / n;
                println!("{category} recall@6={recall:.8} n={n}");
                passed &= recall >= floor;
            }
            if passed {
                Ok(())
            } else {
                Err(Error::Invalid)
            }
        }
        ["tune", "retrieval", "--dev", path] => {
            let platform = System::new(Default::default());
            let bytes = platform.read(path).map_err(|_| Error::Invalid)?;
            let (f, d, b) = db.tune(&bytes, &FakeEmbedder)?;
            println!("F0.5={f} dense={d} bm25={b}");
            Ok(())
        }
        ["export"] => io::stdout()
            .lock()
            .write_all(&db.export()?)
            .map_err(|_| Error::Invalid),
        ["import"] => {
            let mut data = Vec::new();
            io::stdin()
                .lock()
                .take(MAX_ARCHIVE as u64 + 1)
                .read_to_end(&mut data)
                .map_err(|_| Error::Invalid)?;
            db.import(&data)
        }
        ["purge"] => db.purge(),
        ["snapshot", path] => db.snapshot(path),
        ["forget", "fact", subject, key] => db.forget_fact(subject, key),
        ["forget", "vault", label] => db.forget_vault(label),
        ["forget", "chunk", text] => db.forget_chunk(text),
        _ => Err(Error::Invalid),
    }
}
