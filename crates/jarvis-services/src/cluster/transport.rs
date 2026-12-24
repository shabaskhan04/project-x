use super::*;
use clients::Deadline;
use rustls::{
    pki_types::{CertificateDer, PrivatePkcs8KeyDer},
    server::WebPkiClientVerifier,
    ClientConfig, RootCertStore, ServerConfig, StreamOwned,
};
use std::{
    io::{BufRead, Read, Write},
    net::{TcpListener, TcpStream},
    sync::Arc,
    time::{Duration, Instant},
};
#[allow(deprecated)] // Match the existing Android ring provider and avoid a second crypto backend.
fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}
const MAX: usize = 1 << 20;
type Result<T> = io::Result<T>;
fn invalid(_: impl Sized) -> io::Error {
    io::ErrorKind::InvalidData.into()
}
fn frame(w: &mut impl Write, b: &[u8]) -> Result<()> {
    if b.len() > MAX {
        return Err(invalid(()));
    }
    w.write_all(&(b.len() as u32).to_be_bytes())?;
    w.write_all(b)?;
    w.flush()
}
fn receive(r: &mut impl Read) -> Result<Vec<u8>> {
    let mut len = [0; 4];
    r.read_exact(&mut len)?;
    let n = u32::from_be_bytes(len) as usize;
    if n > MAX {
        return Err(invalid(()));
    }
    let mut b = vec![0; n];
    r.read_exact(&mut b)?;
    Ok(b)
}
trait NodeFiles: Fs {
    fn revoke(&self) -> Result<()>;
    fn activate(&self) -> Result<()>;
    fn take_code(&self) -> Result<(Secret<Vec<u8>>, u128)>;
}
impl NodeFiles for System {
    fn revoke(&self) -> Result<()> {
        for name in ["peer.der", "pending.der", "jarvis-pair.code"] {
            if let Err(e) = std::fs::remove_file(name) {
                if e.kind() != io::ErrorKind::NotFound {
                    return Err(e);
                }
            }
        }
        Ok(())
    }
    fn activate(&self) -> Result<()> {
        std::fs::rename("pending.der", "peer.der")
    }
    fn take_code(&self) -> Result<(Secret<Vec<u8>>, u128)> {
        let code = self.read("jarvis-pair.code").map_err(invalid)?;
        let age = std::fs::metadata("jarvis-pair.code")?
            .modified()?
            .elapsed()
            .map_err(invalid)?;
        std::fs::remove_file("jarvis-pair.code")?;
        if age >= Duration::from_secs(300) {
            return Err(invalid(()));
        }
        Ok((Secret::new(code), age.as_millis()))
    }
}
pub fn remove() -> Result<()> {
    System::new(Default::default()).revoke()
}
struct Identity {
    own: Vec<CertificateDer<'static>>,
    key: rustls::pki_types::PrivateKeyDer<'static>,
    pin: CertificateDer<'static>,
    roots: RootCertStore,
}
impl Identity {
    fn load(fs: &impl Fs, pair: bool, dir: Option<&str>) -> Result<Self> {
        let path = |name: &str| match dir {
            Some(d) if !d.is_empty() && !d.contains("..") && d.len() <= 512 => {
                format!("{}/{}", d.trim_end_matches('/'), name)
            }
            _ => name.to_string(),
        };
        let read = |p: &str| fs.read(&path(p)).map_err(invalid);
        let pin = CertificateDer::from(read(if pair { "pending.der" } else { "peer.der" })?);
        let mut roots = RootCertStore::empty();
        roots.add(pin.clone()).map_err(invalid)?;
        Ok(Self {
            own: vec![read("node.der")?.into()],
            key: PrivatePkcs8KeyDer::from(read("key.der")?).into(),
            pin,
            roots,
        })
    }
    fn check(pin: &CertificateDer, chain: Option<&[CertificateDer]>) -> Result<()> {
        if chain.and_then(|v| v.first()) != Some(pin) {
            return Err(invalid(()));
        }
        Ok(())
    }
}
#[derive(Serialize, Deserialize)]
enum Op {
    Pair,
    Heartbeat,
    Run(Role),
    /// Typed logical Cortex operation. Only names from `CORTEX_OPS` are valid.
    Cortex(String),
}

/// Logical operations that Cortex may expose over the authenticated peer
/// channel. Names are fixed; remote callers cannot invent operations.
pub type CortexHandler<'a> = dyn FnMut(&str, &[u8]) -> Result<Vec<u8>> + 'a;

pub const CORTEX_OPS: &[&str] = &[
    "cluster.health",
    "cluster.capabilities",
    "agent.execute",
    "agent.cancel",
    "agent.status",
    "graph.query",
    "graph.expand",
    "graph.sync",
    "graph.rebuild",
    "memory.extract",
    "memory.enrich",
    "embedding.generate",
    "workflow.execute",
    "proactive.status",
    "proactive.configure",
    "workflow.tick",
    "workflow.save",
    "workflow.runs",
    "inference.request",
    "inference.cancel",
    "embedding.request",
];
fn valid_cortex_op(name: &str) -> bool {
    CORTEX_OPS.contains(&name)
}
pub struct Peer {
    addr: SocketAddr,
    fs: System,
    dir: Option<String>,
}
impl Peer {
    pub fn new(addr: SocketAddr) -> Self {
        Self {
            addr,
            fs: System::new(Default::default()),
            dir: None,
        }
    }
    /// Peer that reads its identity files from an explicit directory instead
    /// of the process working directory. Used by the gateway so the service
    /// does not need to change its working directory to reach Cortex.
    pub fn with_dir(addr: SocketAddr, dir: impl Into<String>) -> Self {
        Self {
            addr,
            fs: System::new(Default::default()),
            dir: Some(dir.into()),
        }
    }
    fn exchange(&self, op: Op, data: &[u8]) -> Result<Vec<u8>> {
        let timeout = if matches!(op, Op::Run(_)) {
            75
        } else if matches!(op, Op::Cortex(_)) {
            100
        } else {
            3
        };
        self.exchange_for(op, data, Duration::from_secs(timeout))
    }
    fn exchange_for(&self, op: Op, data: &[u8], timeout: Duration) -> Result<Vec<u8>> {
        let pair = matches!(op, Op::Pair);
        let id = Identity::load(&self.fs, pair, self.dir.as_deref())?;
        let cfg = ClientConfig::builder_with_provider(provider())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(invalid)?
            .with_root_certificates(id.roots)
            .with_client_auth_cert(id.own, id.key)
            .map_err(invalid)?;
        let conn = rustls::ClientConnection::new(
            Arc::new(cfg),
            "jarvis.local".try_into().map_err(invalid)?,
        )
        .map_err(invalid)?;
        // Every exchange is bounded. The caller selects a deadline inside the
        // same 1–100 s safety window as the default operation deadlines.
        let end = Instant::now() + timeout.clamp(Duration::from_secs(1), Duration::from_secs(100));
        let socket = TcpStream::connect_timeout(&self.addr, Duration::from_secs(1))?.into();
        let mut tls = StreamOwned::new(conn, Deadline { socket, end });
        tls.conn.complete_io(&mut tls.sock)?;
        Identity::check(&id.pin, tls.conn.peer_certificates())?;
        frame(&mut tls, &serde_json::to_vec(&op)?)?;
        frame(&mut tls, data)?;
        receive(&mut tls)
    }
    pub fn pair(&self) -> Result<()> {
        let (code, _) = self.fs.take_code()?;
        if self.exchange(Op::Pair, code.expose())? != b"ok" {
            return Err(invalid(()));
        }
        self.fs.activate()
    }
    pub(super) fn health(&self) -> Result<Health> {
        Ok(serde_json::from_slice(&self.exchange(Op::Heartbeat, &[])?)?)
    }
    pub(super) fn request(&self, r: Role, data: &[u8]) -> Result<Vec<u8>> {
        self.exchange(Op::Run(r), data)
    }
    /// Call one typed logical Cortex operation on the paired peer.
    pub fn cortex(&self, op: &str, data: &[u8]) -> Result<Vec<u8>> {
        self.cortex_with_timeout(op, data, Duration::from_secs(100))
    }
    /// Call one Cortex operation with an explicit bounded deadline. Request
    /// path callers use short deadlines; sync and agent runs use a bounded
    /// larger budget.
    pub fn cortex_with_timeout(&self, op: &str, data: &[u8], timeout: Duration) -> Result<Vec<u8>> {
        if !valid_cortex_op(op) || data.len() > MAX {
            return Err(invalid(()));
        }
        self.exchange_for(Op::Cortex(op.to_string()), data, timeout)
    }
    /// Pair with a pending invite, as used by `cortexd nodes pair`.
    pub fn pair_code(&self) -> Result<()> {
        self.pair()
    }
}
trait Listener: Net {
    fn serve(&self, addr: SocketAddr, m: &mut ServiceManager<System>) -> Result<()>;
}
impl Listener for System {
    fn serve(&self, addr: SocketAddr, m: &mut ServiceManager<System>) -> Result<()> {
        let listener = TcpListener::bind(addr)?;
        listener.set_nonblocking(true)?;
        let mut invite = if self.read("peer.der").is_err() {
            let (code, age) = self.take_code()?;
            let mut invite = Invite::new(code.expose().clone(), self.elapsed_ms())?;
            invite.until -= age;
            Some(invite)
        } else {
            None
        };
        loop {
            m.tick();
            match listener.accept() {
                Ok((socket, _)) => {
                    let _ = handle(self, m, socket, &mut invite);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => self.sleep_ms(20),
                Err(e) => return Err(e),
            }
        }
    }
}
fn handle(
    fs: &System,
    m: &mut ServiceManager<System>,
    socket: TcpStream,
    invite: &mut Option<Invite>,
) -> Result<()> {
    let id = Identity::load(fs, invite.is_some(), None)?;
    let auth = WebPkiClientVerifier::builder_with_provider(Arc::new(id.roots), provider())
        .build()
        .map_err(invalid)?;
    let cfg = ServerConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(invalid)?
        .with_client_cert_verifier(auth)
        .with_single_cert(id.own, id.key)
        .map_err(invalid)?;
    let mut tls = StreamOwned::new(
        rustls::ServerConnection::new(Arc::new(cfg)).map_err(invalid)?,
        Deadline {
            socket: socket.into(),
            end: Instant::now() + Duration::from_secs(4),
        },
    );
    tls.conn.complete_io(&mut tls.sock)?;
    Identity::check(&id.pin, tls.conn.peer_certificates())?;
    let op = serde_json::from_slice(&receive(&mut tls)?)?;
    let body = receive(&mut tls)?;
    let reply = match op {
        Op::Pair => {
            if !invite
                .as_mut()
                .is_some_and(|v| v.accept(&body, fs.elapsed_ms()))
            {
                return Err(invalid(()));
            }
            fs.activate()?;
            *invite = None;
            b"ok".to_vec()
        }
        _ if invite.is_some() => return Err(invalid(())),
        Op::Heartbeat => serde_json::to_vec(&Health::sample(m))?,
        Op::Cortex(_) => return Err(invalid(())),
        Op::Run(r) => {
            if !Health::sample(m).admits(r) {
                return Err(invalid(()));
            }
            if r == Role::Tier2 {
                for role in [Role::Chat, Role::Embed, Role::Stt, Role::Tts, Role::Rerank] {
                    if m.services.contains_key(&role) {
                        m.stop(role, false)
                    }
                }
            }
            let result = m.run(r, &mut |ep| infer(ep, r, &body));
            if r == Role::Tier2 {
                m.stop(r, false)
            }
            result.map_err(invalid)?
        }
    };
    tls.sock.end = Instant::now() + Duration::from_secs(3);
    frame(&mut tls, &reply)
}
/// Serve the Cortex operation channel on the paired identity. Existing
/// service roles and pairing/heartbeat frames are unchanged; Cortex operations
/// are handled by the supplied application handler after mutual TLS and peer
/// pin verification. Requests are bounded by the 1 MiB frame limit and the
/// handler's own protocol validation.
pub fn daemon_cortex(addr: SocketAddr, handler: &mut CortexHandler) -> Result<()> {
    daemon_cortex_in(addr, None, handler)
}

/// Same channel, reading identity files from an explicit directory. Used by
/// tests and hosts that keep Cortex identity files outside the process cwd.
pub fn daemon_cortex_in(
    addr: SocketAddr,
    dir: Option<&str>,
    handler: &mut CortexHandler,
) -> Result<()> {
    let fs = System::new(Default::default());
    let mut m = ServiceManager::new(System::new(Default::default()), "").map_err(invalid)?;
    let listener = TcpListener::bind(addr)?;
    listener.set_nonblocking(true)?;
    let has_peer = match dir {
        Some(d) if !d.is_empty() && !d.contains("..") => {
            std::fs::metadata(format!("{}/peer.der", d.trim_end_matches('/'))).is_ok()
        }
        _ => fs.read("peer.der").is_ok(),
    };
    let mut invite = if !has_peer {
        let (code, age) = fs.take_code()?;
        let mut invite = Invite::new(code.expose().clone(), fs.elapsed_ms())?;
        invite.until -= age;
        Some(invite)
    } else {
        None
    };
    loop {
        m.tick();
        match listener.accept() {
            Ok((socket, _)) => {
                let _ = handle_cortex(&fs, &mut m, socket, &mut invite, dir, handler);
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => fs.sleep_ms(20),
            Err(e) => return Err(e),
        }
    }
}

fn handle_cortex(
    fs: &System,
    m: &mut ServiceManager<System>,
    socket: TcpStream,
    invite: &mut Option<Invite>,
    dir: Option<&str>,
    handler: &mut CortexHandler,
) -> Result<()> {
    let id = Identity::load(fs, invite.is_some(), dir)?;
    let auth = WebPkiClientVerifier::builder_with_provider(Arc::new(id.roots), provider())
        .build()
        .map_err(invalid)?;
    let cfg = ServerConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(invalid)?
        .with_client_cert_verifier(auth)
        .with_single_cert(id.own, id.key)
        .map_err(invalid)?;
    let mut tls = StreamOwned::new(
        rustls::ServerConnection::new(Arc::new(cfg)).map_err(invalid)?,
        Deadline {
            socket: socket.into(),
            end: Instant::now() + Duration::from_secs(4),
        },
    );
    tls.conn.complete_io(&mut tls.sock)?;
    Identity::check(&id.pin, tls.conn.peer_certificates())?;
    let op: Op = serde_json::from_slice(&receive(&mut tls)?)?;
    let body = receive(&mut tls)?;
    let reply = match op {
        Op::Pair => {
            if !invite
                .as_mut()
                .is_some_and(|v| v.accept(&body, fs.elapsed_ms()))
            {
                return Err(invalid(()));
            }
            fs.activate()?;
            *invite = None;
            b"ok".to_vec()
        }
        _ if invite.is_some() => return Err(invalid(())),
        Op::Heartbeat => serde_json::to_vec(&Health::sample(m))?,
        Op::Cortex(name) => {
            if !valid_cortex_op(&name) {
                return Err(invalid(()));
            }
            // The handler owns its own time budget; keep a hard socket bound.
            tls.sock.end = Instant::now() + Duration::from_secs(95);
            handler(&name, &body)?
        }
        Op::Run(_) => return Err(invalid(())),
    };
    tls.sock.end = Instant::now() + Duration::from_secs(3);
    frame(&mut tls, &reply)
}

#[derive(Deserialize)]
struct Job {
    role: Role,
    policy: Policy,
    data: Vec<u8>,
}
pub fn daemon(mode: &str, addr: SocketAddr) -> Result<()> {
    let fs = System::new(Default::default());
    let peer = Peer::new(addr);
    if mode == "pair" {
        return peer.pair();
    }
    if mode == "health" {
        println!(
            "{}",
            String::from_utf8(peer.exchange(Op::Heartbeat, &[])?).map_err(invalid)?
        );
        return Ok(());
    }
    let config = fs.read("services.toml").map_err(invalid)?;
    let mut m = ServiceManager::new(
        System::new(Default::default()),
        std::str::from_utf8(&config).map_err(invalid)?,
    )
    .map_err(invalid)?;
    if mode == "extension" {
        return fs.serve(addr, &mut m);
    }
    if mode != "primary" {
        return Err(invalid(()));
    }
    let mut cluster = Cluster::new(peer);
    let mut input = io::stdin().lock();
    loop {
        let mut line = vec![];
        if input
            .by_ref()
            .take(5 * MAX as u64)
            .read_until(b'\n', &mut line)?
            == 0
        {
            return Ok(());
        }
        if line.last() != Some(&b'\n') {
            return Err(invalid(()));
        }
        let job: Job = serde_json::from_slice(&line)?;
        let out = cluster.call(&mut m, job.role, job.policy, job.data.len(), |ep| {
            infer(ep, job.role, &job.data)
        });
        serde_json::to_writer(io::stdout(), &out.ok())?;
        println!();
        m.tick();
    }
}
