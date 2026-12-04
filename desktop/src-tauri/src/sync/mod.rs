//! Wi-Fi sync: the notes folder kept the same on the person's own devices, copied
//! directly between them over the local network. No server and no account.
//!
//! Devices pair once (a QR code or a short code shown on one, entered on the
//! other), find each other on the network with mDNS, and talk over an encrypted
//! Noise connection that only paired devices can open. Each pair remembers what
//! both had after their last sync, so it can tell who changed what: one-sided
//! changes are copied across, deletes go to the trash on the other side, and a
//! note changed on both is merged line by line or, if the same lines changed,
//! kept twice ("Plan (conflict, Pixel 8).md") for the person to choose.

pub mod files;
pub mod merge;
pub mod plan;
pub mod store;
pub mod wire;

use crate::vault::Vault;
use files::HashCache;
use plan::{Action, Hashes};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use store::{hex, id_of, unhex, Peer, Settings, Store};
use wire::Channel;

pub type Result<T> = std::result::Result<T, String>;

/// The mDNS service shadow notes devices announce themselves as.
pub const SERVICE: &str = "_shadownotes._tcp.local.";
/// The port tried first, so an address remembered or in a QR code stays right.
pub const PORT: u16 = 47821;
/// How often devices check with each other when nothing else prompts it.
const INTERVAL: Duration = Duration::from_secs(60);
/// A pairing code works for this long.
const PAIRING_TIME: Duration = Duration::from_secs(10 * 60);
/// Wrong codes allowed before pairing stops, so a code can't be guessed.
const PAIRING_TRIES: u32 = 5;

/// The engine running in this process, for Android's background sync.
static RUNNING: OnceLock<Arc<Engine>> = OnceLock::new();

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// What one device asks of another.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "camelCase")]
enum Req {
    Hello { name: String, port: u16 },
    Manifest,
    Get { path: String, hash: String },
    /// Followed by the file's bytes.
    Put { path: String, expect: Option<String>, hash: String },
    Trash { path: String, expect: String },
    Finish { base: Hashes },
    Bye,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "camelCase")]
enum Resp {
    Hello { name: String, port: u16 },
    Manifest { files: Hashes },
    /// Followed by the file's bytes.
    Blob,
    Missing,
    Ok,
    /// The file changed in the meantime; nothing was done.
    Stale,
    /// Already syncing with this device; try again shortly.
    Busy,
    Error { message: String },
}

/// What the app shows about sync.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub id: String,
    pub name: String,
    pub background: bool,
    pub listening: bool,
    pub pairing: Option<PairingInfo>,
    pub peers: Vec<PeerStatus>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingInfo {
    /// As shown: "K7Q4-M2XP".
    pub code: String,
    /// The QR code to scan, as an SVG data: URL.
    pub qr: String,
    /// Seconds left.
    pub expires_in: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerStatus {
    pub id: String,
    pub name: String,
    pub online: bool,
    pub syncing: bool,
    pub last_sync: Option<u64>,
    pub error: Option<String>,
}

/// How a sync with one device went.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    pub received: usize,
    pub sent: usize,
    pub merged: usize,
    pub conflicts: usize,
}

#[derive(Default)]
struct Live {
    online: bool,
    error: Option<String>,
    /// Addresses mDNS reported just now.
    seen: Vec<SocketAddr>,
}

struct Pairing {
    code: String,
    until: Instant,
    failures: u32,
}

#[derive(Default)]
struct Wake {
    poked: bool,
    stop: bool,
}

pub enum Event {
    /// Something in the status changed.
    Changed,
    /// Paired with a new device, by name.
    Paired(String),
}

type Notify = Box<dyn Fn(Event) + Send + Sync>;

pub struct Engine {
    vault: Arc<Vault>,
    store: Store,
    private: Vec<u8>,
    public: Vec<u8>,
    id: String,
    peers: Mutex<Vec<Peer>>,
    settings: Mutex<Settings>,
    live: Mutex<HashMap<String, Live>>,
    busy: Mutex<HashSet<String>>,
    pairing: Mutex<Option<Pairing>>,
    cache: HashCache,
    port: Mutex<Option<u16>>,
    mdns: Mutex<Option<mdns_sd::ServiceDaemon>>,
    /// Pairing hosts mDNS has seen, for "Enter a code".
    hosts: Mutex<Vec<SocketAddr>>,
    /// False for Android's background job, which only reaches out: the app (when it
    /// runs) is the one that answers.
    listens: bool,
    wake: (Mutex<Wake>, Condvar),
    notify: Notify,
}

/// This device's name if the person hasn't picked one: the phone's model, or the computer's name.
fn default_name() -> String {
    if let Ok(n) = std::env::var("SHADOW_DEVICE") {
        if !n.trim().is_empty() {
            return n.trim().to_string();
        }
    }
    let host = gethostname::gethostname().to_string_lossy().trim().to_string();
    if host.is_empty() || host == "localhost" {
        "This device".into()
    } else {
        host
    }
}

/// A fresh pairing code: 8 characters a person can read out and type.
fn new_code() -> String {
    const ALPHABET: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let mut raw = [0u8; 8];
    getrandom::fill(&mut raw).expect("no randomness");
    let s: String = raw.iter().map(|b| ALPHABET[(*b as usize) % ALPHABET.len()] as char).collect();
    format!("{}-{}", &s[..4], &s[4..])
}

/// This device's addresses on local networks, for the QR code.
fn local_addrs(port: u16) -> Vec<String> {
    let mut out: Vec<String> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| !i.is_loopback())
        .filter_map(|i| match i.ip() {
            IpAddr::V4(v4) if v4.is_private() => Some(format!("{v4}:{port}")),
            _ => None,
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

fn qr_data_url(text: &str) -> String {
    use base64::Engine as _;
    let svg = qrcode::QrCode::new(text.as_bytes())
        .map(|c| {
            c.render::<qrcode::render::svg::Color>()
                .min_dimensions(232, 232)
                .quiet_zone(true)
                .dark_color(qrcode::render::svg::Color("#1c1c1c"))
                .light_color(qrcode::render::svg::Color("#ffffff"))
                .build()
        })
        .unwrap_or_default();
    format!("data:image/svg+xml;base64,{}", base64::engine::general_purpose::STANDARD.encode(svg))
}

/// Reads "shadownotes:pair?c=K7Q4M2XP&a=192.168.1.5:47821,10.0.0.4:47821" from a QR code.
pub fn parse_pairing(text: &str) -> Option<(String, Vec<String>)> {
    let rest = text.trim().strip_prefix("shadownotes:pair?")?;
    let mut code = None;
    let mut addrs = Vec::new();
    for pair in rest.split('&') {
        match pair.split_once('=') {
            Some(("c", c)) => code = Some(c.to_string()),
            Some(("a", a)) => addrs = a.split(',').filter(|s| !s.is_empty()).map(str::to_string).collect(),
            _ => {}
        }
    }
    Some((code?, addrs))
}

fn connect(addr: &str) -> Option<(TcpStream, SocketAddr)> {
    let sock = addr.to_socket_addrs().ok()?.next()?;
    let stream = TcpStream::connect_timeout(&sock, Duration::from_secs(3)).ok()?;
    Some((stream, sock))
}

impl Engine {
    /// Sets up sync for the notes folder in `vault`, remembering things in `dir`.
    /// Nothing listens on the network until a device is paired or pairing starts.
    pub fn new(vault: Arc<Vault>, dir: impl Into<std::path::PathBuf>, notify: Notify) -> Result<Arc<Self>> {
        let store = Store::open(dir)?;
        let identity = store.identity()?;
        let private = unhex(&identity.private).ok_or("bad key")?;
        let public = unhex(&identity.public).ok_or("bad key")?;
        let mut settings = store.settings();
        if settings.name.trim().is_empty() {
            settings.name = default_name();
        }
        let engine = Arc::new(Self {
            vault,
            peers: Mutex::new(store.peers()),
            store,
            id: id_of(&public),
            private,
            public,
            settings: Mutex::new(settings),
            live: Mutex::default(),
            busy: Mutex::default(),
            pairing: Mutex::default(),
            cache: HashCache::default(),
            port: Mutex::default(),
            mdns: Mutex::default(),
            hosts: Mutex::default(),
            listens: true,
            wake: (Mutex::default(), Condvar::new()),
            notify,
        });
        Ok(engine)
    }

    /// Starts the background work: listening and syncing (if any device is paired).
    pub fn start(self: &Arc<Self>) {
        let _ = RUNNING.set(self.clone());
        if !self.peers.lock().unwrap().is_empty() {
            self.ensure_network();
        }
        let me = self.clone();
        std::thread::spawn(move || me.scheduler());
    }

    /// The engine running in this process, if the app started one.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn running() -> Option<Arc<Engine>> {
        RUNNING.get().cloned()
    }

    pub fn name(&self) -> String {
        self.settings.lock().unwrap().name.clone()
    }

    pub fn has_peers(&self) -> bool {
        !self.peers.lock().unwrap().is_empty()
    }

    pub fn keeps_running(&self) -> bool {
        self.settings.lock().unwrap().background && self.has_peers()
    }

    /// Asks for a sync soon (something changed, or the person asked).
    pub fn poke(&self) {
        let (lock, cv) = &self.wake;
        lock.lock().unwrap().poked = true;
        cv.notify_all();
    }

    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn stop(&self) {
        let (lock, cv) = &self.wake;
        lock.lock().unwrap().stop = true;
        cv.notify_all();
        if let Some(d) = self.mdns.lock().unwrap().take() {
            let _ = d.shutdown();
        }
    }

    fn changed(&self) {
        (self.notify)(Event::Changed);
    }

    pub fn status(&self) -> Status {
        let peers = self.peers.lock().unwrap().clone();
        let live = self.live.lock().unwrap();
        let busy = self.busy.lock().unwrap();
        let settings = self.settings.lock().unwrap().clone();
        let pairing = self.pairing.lock().unwrap();
        let port = *self.port.lock().unwrap();
        let pairing = pairing.as_ref().filter(|p| p.until > Instant::now()).map(|p| {
            let addrs = port.map(local_addrs).unwrap_or_default();
            let text = format!("shadownotes:pair?c={}&a={}", wire::normalize_code(&p.code), addrs.join(","));
            PairingInfo { code: p.code.clone(), qr: qr_data_url(&text), expires_in: p.until.saturating_duration_since(Instant::now()).as_secs() }
        });
        Status {
            id: self.id.clone(),
            name: settings.name,
            background: settings.background,
            listening: port.is_some(),
            pairing,
            peers: peers
                .iter()
                .map(|p| {
                    let l = live.get(&p.id);
                    PeerStatus {
                        id: p.id.clone(),
                        name: p.name.clone(),
                        online: l.is_some_and(|l| l.online),
                        syncing: busy.contains(&p.id),
                        last_sync: p.last_sync,
                        error: l.and_then(|l| l.error.clone()),
                    }
                })
                .collect(),
        }
    }

    pub fn set_name(&self, name: &str) -> Result<()> {
        let name = name.trim().chars().filter(|c| !c.is_control()).take(40).collect::<String>();
        if name.is_empty() {
            return Err("the name is empty".into());
        }
        let s = {
            let mut s = self.settings.lock().unwrap();
            s.name = name;
            s.clone()
        };
        self.store.save_settings(&s)?;
        self.announce();
        self.changed();
        Ok(())
    }

    pub fn set_background(&self, on: bool) -> Result<()> {
        let s = {
            let mut s = self.settings.lock().unwrap();
            s.background = on;
            s.clone()
        };
        self.store.save_settings(&s)?;
        self.changed();
        Ok(())
    }

    pub fn forget(&self, id: &str) -> Result<()> {
        let mut peers = self.peers.lock().unwrap();
        peers.retain(|p| p.id != id);
        self.store.save_peers(&peers)?;
        drop(peers);
        self.store.forget(id);
        self.live.lock().unwrap().remove(id);
        self.changed();
        Ok(())
    }

    // ---- network ----

    /// Listens for the other devices and announces this one, once.
    fn ensure_network(self: &Arc<Self>) -> bool {
        let mut port = self.port.lock().unwrap();
        if port.is_some() {
            return true;
        }
        let listener = TcpListener::bind(("0.0.0.0", PORT)).or_else(|_| TcpListener::bind(("0.0.0.0", 0)));
        let listener = match listener {
            Ok(l) => l,
            Err(e) => {
                eprintln!("shadow notes: sync can't listen: {e}");
                return false;
            }
        };
        let Ok(addr) = listener.local_addr() else { return false };
        *port = Some(addr.port());
        drop(port);
        let me = self.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let me = me.clone();
                std::thread::spawn(move || me.answer(stream));
            }
        });
        self.browse();
        self.announce();
        true
    }

    /// Looks for the other devices on the network (mDNS), once.
    fn browse(self: &Arc<Self>) {
        // Tests talk over loopback only.
        if cfg!(test) || self.mdns.lock().unwrap().is_some() {
            return;
        }
        match mdns_sd::ServiceDaemon::new() {
            Ok(d) => {
                if let Ok(rx) = d.browse(SERVICE) {
                    let me = self.clone();
                    std::thread::spawn(move || {
                        while let Ok(ev) = rx.recv() {
                            me.discovered(ev);
                        }
                    });
                }
                *self.mdns.lock().unwrap() = Some(d);
            }
            Err(e) => eprintln!("shadow notes: sync can't use mDNS, using remembered addresses only: {e}"),
        }
    }

    /// (Re)announces this device on the network, with whether it is pairing.
    fn announce(&self) {
        let Some(port) = *self.port.lock().unwrap() else { return };
        let pairing = self.pairing.lock().unwrap().as_ref().is_some_and(|p| p.until > Instant::now());
        let mdns = self.mdns.lock().unwrap();
        let Some(d) = mdns.as_ref() else { return };
        let props: HashMap<String, String> = [
            ("id".to_string(), self.id.clone()),
            ("name".to_string(), self.name()),
            ("pair".to_string(), if pairing { "1".into() } else { "0".into() }),
            ("v".to_string(), wire::VERSION.to_string()),
        ]
        .into_iter()
        .collect();
        let host = format!("shadow-{}.local.", self.id);
        match mdns_sd::ServiceInfo::new(SERVICE, &self.id, &host, "", port, props) {
            Ok(info) => {
                if let Err(e) = d.register(info.enable_addr_auto()) {
                    eprintln!("shadow notes: sync can't announce itself: {e}");
                }
            }
            Err(e) => eprintln!("shadow notes: sync can't announce itself: {e}"),
        }
    }

    fn discovered(self: &Arc<Self>, ev: mdns_sd::ServiceEvent) {
        match ev {
            mdns_sd::ServiceEvent::ServiceResolved(info) => {
                let Some(id) = info.get_property_val_str("id").map(str::to_string) else { return };
                if id == self.id {
                    return;
                }
                let addrs: Vec<SocketAddr> = info.get_addresses_v4().into_iter().map(|ip| SocketAddr::new(IpAddr::V4(ip), info.get_port())).collect();
                if info.get_property_val_str("pair") == Some("1") {
                    let mut hosts = self.hosts.lock().unwrap();
                    for a in &addrs {
                        if !hosts.contains(a) {
                            hosts.push(*a);
                        }
                    }
                }
                let known = self.peers.lock().unwrap().iter().any(|p| p.id == id);
                if known {
                    let came_online = {
                        let mut live = self.live.lock().unwrap();
                        let l = live.entry(id).or_default();
                        let was = l.online;
                        l.online = true;
                        l.seen = addrs;
                        !was
                    };
                    if came_online {
                        self.changed();
                        self.poke();
                    }
                }
            }
            mdns_sd::ServiceEvent::ServiceRemoved(_, fullname) => {
                let id = mdns_sd::instance_name_unescaped(&fullname);
                let mut live = self.live.lock().unwrap();
                if let Some(l) = live.get_mut(&id) {
                    l.online = false;
                    l.seen.clear();
                    drop(live);
                    self.changed();
                }
            }
            _ => {}
        }
    }

    // ---- pairing ----

    /// Shows a code (and QR code) another device can pair with, for ten minutes.
    pub fn pair_start(self: &Arc<Self>) -> Result<PairingInfo> {
        if !self.ensure_network() {
            return Err("this device can't listen on the network, so it can't pair".into());
        }
        *self.pairing.lock().unwrap() = Some(Pairing { code: new_code(), until: Instant::now() + PAIRING_TIME, failures: 0 });
        self.hosts.lock().unwrap().clear();
        self.announce();
        self.changed();
        self.status().pairing.ok_or_else(|| "pairing did not start".into())
    }

    pub fn pair_stop(&self) {
        if self.pairing.lock().unwrap().take().is_some() {
            self.announce();
            self.changed();
        }
    }

    /// Pairs with the device showing `code`, at `addrs` (from its QR code) or found
    /// on the network. Returns the other device's name.
    pub fn pair_join(self: &Arc<Self>, code: &str, addrs: &[String]) -> Result<String> {
        let code = wire::normalize_code(code);
        if code.len() != 8 {
            return Err("the code has 8 letters and numbers, like K7Q4-M2XP".into());
        }
        self.ensure_network();
        let mut tried = HashSet::new();
        let deadline = Instant::now() + Duration::from_secs(8);
        let mut last_error = None;
        loop {
            let mut candidates: Vec<String> = addrs.to_vec();
            candidates.extend(self.hosts.lock().unwrap().iter().map(|a| a.to_string()));
            for addr in candidates {
                if !tried.insert(addr.clone()) {
                    continue;
                }
                match self.pair_with(&addr, &code) {
                    Ok(name) => return Ok(name),
                    Err(e) => last_error = Some(e),
                }
            }
            if Instant::now() > deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(400));
        }
        Err(last_error.unwrap_or_else(|| {
            "no device showing a pairing code was found. Check both are on the same Wi-Fi and the code is still showing".into()
        }))
    }

    fn pair_with(self: &Arc<Self>, addr: &str, code: &str) -> Result<String> {
        let (stream, sock) = connect(addr).ok_or_else(|| format!("couldn't reach {addr}"))?;
        let mut ch = Channel::connect(stream, &self.private, Some(code))?;
        if ch.remote_key == self.public {
            return Err("that's this device".into());
        }
        let Resp::Hello { name, port } = ch.recv().map_err(|_| "the code didn't match".to_string())? else {
            return Err("unexpected answer".into());
        };
        let my_port = self.port.lock().unwrap().unwrap_or(PORT);
        ch.send(&Req::Hello { name: self.name(), port: my_port })?;
        let Resp::Ok = ch.recv()? else { return Err("pairing was refused".into()) };
        let peer_addr = SocketAddr::new(sock.ip(), port).to_string();
        let key = ch.remote_key.clone();
        self.add_peer(&key, &name, &peer_addr)?;
        self.poke();
        Ok(name)
    }

    fn add_peer(&self, key: &[u8], name: &str, addr: &str) -> Result<()> {
        let id = id_of(key);
        let mut peers = self.peers.lock().unwrap();
        peers.retain(|p| p.id != id);
        peers.push(Peer { id: id.clone(), name: name.to_string(), key: hex(key), addrs: vec![addr.to_string()], last_sync: None, paired_at: now_ms() });
        self.store.save_peers(&peers)?;
        drop(peers);
        // A fresh start: whatever an earlier pairing remembered is gone.
        self.store.forget(&id);
        self.live.lock().unwrap().entry(id).or_default().online = true;
        self.changed();
        Ok(())
    }

    /// Answers a connection from another device.
    fn answer(self: &Arc<Self>, mut stream: TcpStream) {
        let Ok(kind) = Channel::kind(&mut stream) else { return };
        match kind {
            wire::KIND_PAIR => self.answer_pairing(stream),
            wire::KIND_SYNC => {
                let Ok(mut ch) = Channel::accept(stream, &self.private, None) else { return };
                let peer = self.peers.lock().unwrap().iter().find(|p| unhex(&p.key).as_deref() == Some(&ch.remote_key[..])).cloned();
                // Only paired devices get anything at all.
                let Some(peer) = peer else { return };
                if !self.busy.lock().unwrap().insert(peer.id.clone()) {
                    let _ = ch.recv::<Req>();
                    let _ = ch.send(&Resp::Busy);
                    return;
                }
                self.changed();
                let result = self.serve(&mut ch, &peer);
                // A finished sync freed itself (see Bye); one cut short frees here.
                if result.is_err() {
                    self.busy.lock().unwrap().remove(&peer.id);
                }
                if let Err(e) = result {
                    eprintln!("shadow notes: sync with {} stopped: {e}", peer.name);
                }
                self.changed();
            }
            _ => {}
        }
    }

    fn answer_pairing(self: &Arc<Self>, stream: TcpStream) {
        let code = {
            let p = self.pairing.lock().unwrap();
            match p.as_ref() {
                Some(p) if p.until > Instant::now() => p.code.clone(),
                _ => return,
            }
        };
        let remote_ip = stream.peer_addr().ok().map(|a| a.ip());
        let mut ch = match Channel::accept(stream, &self.private, Some(&code)) {
            Ok(ch) => ch,
            Err(_) => {
                let mut p = self.pairing.lock().unwrap();
                if let Some(pp) = p.as_mut() {
                    pp.failures += 1;
                    if pp.failures >= PAIRING_TRIES {
                        *p = None;
                        drop(p);
                        self.announce();
                        self.changed();
                    }
                }
                return;
            }
        };
        let my_port = self.port.lock().unwrap().unwrap_or(PORT);
        let done = (|| -> Result<String> {
            ch.send(&Resp::Hello { name: self.name(), port: my_port })?;
            let Req::Hello { name, port } = ch.recv()? else { return Err("unexpected message".into()) };
            let addr = remote_ip.map(|ip| SocketAddr::new(ip, port).to_string()).unwrap_or_default();
            self.add_peer(&ch.remote_key, &name, &addr)?;
            // One pairing per code.
            *self.pairing.lock().unwrap() = None;
            ch.send(&Resp::Ok)?;
            Ok(name)
        })();
        if let Ok(name) = done {
            self.announce();
            (self.notify)(Event::Paired(name));
            self.changed();
            self.poke();
        }
    }

    // ---- syncing ----

    fn scheduler(self: Arc<Self>) {
        loop {
            {
                let (lock, cv) = &self.wake;
                let mut w = lock.lock().unwrap();
                if !w.poked && !w.stop {
                    w = cv.wait_timeout(w, INTERVAL).unwrap().0;
                }
                if w.stop {
                    return;
                }
                let poked = w.poked;
                w.poked = false;
                drop(w);
                // A burst of changes (typing, an agent at work) becomes one sync.
                if poked {
                    std::thread::sleep(Duration::from_millis(1500));
                    lock.lock().unwrap().poked = false;
                }
            }
            self.expire_pairing();
            self.sync_all();
        }
    }

    fn expire_pairing(&self) {
        let expired = self.pairing.lock().unwrap().as_ref().is_some_and(|p| p.until <= Instant::now());
        if expired {
            self.pair_stop();
        }
    }

    /// Syncs with every paired device it can reach. Returns how many it reached.
    pub fn sync_all(self: &Arc<Self>) -> usize {
        let peers = self.peers.lock().unwrap().clone();
        if peers.is_empty() {
            return 0;
        }
        if self.listens {
            self.ensure_network();
        }
        let mut reached = 0;
        for peer in peers {
            for attempt in 0..3 {
                match self.sync_with(&peer) {
                    Ok(Some(_)) => {
                        reached += 1;
                        break;
                    }
                    // Busy: the other device is syncing with this one right now.
                    // The two devices wait different times, so they don't keep colliding.
                    Ok(None) if attempt < 2 => {
                        let stagger = if self.id > peer.id { 900 } else { 0 };
                        std::thread::sleep(Duration::from_millis(500 + 600 * attempt + stagger))
                    }
                    Ok(None) => {}
                    Err(_) => break,
                }
            }
        }
        reached
    }

    /// One sync with `peer`. None if either side was busy.
    pub fn sync_with(self: &Arc<Self>, peer: &Peer) -> Result<Option<Report>> {
        if !self.busy.lock().unwrap().insert(peer.id.clone()) {
            return Ok(None);
        }
        self.changed();
        let result = self.sync_inner(peer);
        self.busy.lock().unwrap().remove(&peer.id);
        {
            let mut live = self.live.lock().unwrap();
            let l = live.entry(peer.id.clone()).or_default();
            match &result {
                Ok(_) => {
                    l.online = true;
                    l.error = None;
                }
                Err(e) if e == "unreachable" => {
                    l.online = false;
                    l.error = None;
                }
                Err(e) => l.error = Some(e.clone()),
            }
        }
        self.changed();
        result
    }

    fn open_channel(&self, peer: &Peer) -> Result<(Channel, String)> {
        let key = unhex(&peer.key).ok_or("bad key")?;
        let mut addrs: Vec<String> = self.live.lock().unwrap().get(&peer.id).map(|l| l.seen.iter().map(|a| a.to_string()).collect()).unwrap_or_default();
        for a in &peer.addrs {
            if !addrs.contains(a) {
                addrs.push(a.clone());
            }
        }
        for addr in addrs {
            let Some((stream, _)) = connect(&addr) else { continue };
            let Ok(ch) = Channel::connect(stream, &self.private, None) else { continue };
            if ch.remote_key != key {
                continue;
            }
            return Ok((ch, addr));
        }
        Err("unreachable".into())
    }

    fn sync_inner(&self, peer: &Peer) -> Result<Option<Report>> {
        let (mut ch, addr) = self.open_channel(peer)?;
        let my_port = self.port.lock().unwrap().unwrap_or(PORT);
        ch.send(&Req::Hello { name: self.name(), port: my_port })?;
        let name = match ch.recv()? {
            Resp::Hello { name, .. } => name,
            Resp::Busy => return Ok(None),
            _ => return Err("unexpected answer".into()),
        };
        self.remember(&peer.id, Some(&name), Some(&addr), None);

        ch.send(&Req::Manifest)?;
        let Resp::Manifest { files: there } = ch.recv()? else { return Err("unexpected answer".into()) };
        let here = files::manifest(&self.vault, &self.cache)?;
        let base = self.store.base(&peer.id);
        let mut report = Report::default();
        let mut next = Hashes::new();
        let keep_old = |next: &mut Hashes, p: &str| {
            if let Some(h) = base.get(p) {
                next.insert(p.to_string(), h.clone());
            }
        };
        let taken = |p: &str| here.contains_key(p) || there.contains_key(p);
        for action in plan::plan(&here, &there, &base) {
            let p = action.path().to_string();
            let (l, r) = (here.get(&p), there.get(&p));
            match action {
                Action::Same(_) => {
                    next.insert(p, l.unwrap().clone());
                }
                Action::Pull(_) => {
                    let r = r.unwrap();
                    match self.fetch(&mut ch, &p, r)? {
                        Some(bytes) if files::write(&self.vault, &p, &bytes, l.map(String::as_str))? => {
                            report.received += 1;
                            next.insert(p, r.clone());
                        }
                        _ => keep_old(&mut next, &p),
                    }
                }
                Action::Push(_) => {
                    let l = l.unwrap();
                    match files::read(&self.vault, &p, l)? {
                        Some(bytes) if self.put(&mut ch, &p, r.cloned(), &bytes)? => {
                            report.sent += 1;
                            next.insert(p, l.clone());
                        }
                        _ => keep_old(&mut next, &p),
                    }
                }
                Action::TrashHere(_) => {
                    if !files::trash(&self.vault, &p, l.unwrap())? {
                        keep_old(&mut next, &p);
                    } else {
                        report.received += 1;
                    }
                }
                Action::TrashThere(_) => {
                    ch.send(&Req::Trash { path: p.clone(), expect: r.unwrap().clone() })?;
                    match ch.recv()? {
                        Resp::Ok => report.sent += 1,
                        _ => keep_old(&mut next, &p),
                    }
                }
                Action::Both(_) => {
                    let (l, r) = (l.unwrap(), r.unwrap());
                    let Some(theirs) = self.fetch(&mut ch, &p, r)? else {
                        keep_old(&mut next, &p);
                        continue;
                    };
                    let Some(mine) = files::read(&self.vault, &p, l)? else {
                        keep_old(&mut next, &p);
                        continue;
                    };
                    match self.resolve_both(&mut ch, &p, l, r, &mine, &theirs, base.get(&p), &name, &taken)? {
                        Resolved::Merged(h) => {
                            report.merged += 1;
                            next.insert(p, h);
                        }
                        Resolved::Took(h) => {
                            report.received += 1;
                            next.insert(p, h);
                        }
                        Resolved::Gave(h) => {
                            report.sent += 1;
                            next.insert(p, h);
                        }
                        Resolved::Both { copy, copy_hash, kept } => {
                            report.conflicts += 1;
                            next.insert(p, kept);
                            next.insert(copy, copy_hash);
                        }
                        Resolved::Later => keep_old(&mut next, &p),
                    }
                }
            }
        }
        ch.send(&Req::Finish { base: next.clone() })?;
        let Resp::Ok = ch.recv()? else { return Err("the other device didn't finish".into()) };
        // Wait for the other side to let go, so a sync straight after this one isn't turned away as busy.
        if ch.send(&Req::Bye).is_ok() {
            let _ = ch.recv::<Resp>();
        }
        self.save_base(&peer.id, &next);
        self.remember(&peer.id, None, None, Some(now_ms()));
        Ok(Some(report))
    }

    #[allow(clippy::too_many_arguments)]
    fn resolve_both(
        &self,
        ch: &mut Channel,
        p: &str,
        l: &str,
        r: &str,
        mine: &[u8],
        theirs: &[u8],
        base: Option<&String>,
        their_name: &str,
        taken: &dyn Fn(&str) -> bool,
    ) -> Result<Resolved> {
        if files::is_note(p) {
            if let (Ok(m), Ok(t)) = (std::str::from_utf8(mine), std::str::from_utf8(theirs)) {
                // The AGENTS.md and CLAUDE.md every new folder starts with give way to
                // the ones the person (or an agent) wrote.
                if base.is_none() {
                    let template = match p {
                        "AGENTS.md" => Some(crate::vault::AGENTS_MD),
                        "CLAUDE.md" => Some(crate::vault::CLAUDE_MD),
                        _ => None,
                    };
                    if template == Some(m) {
                        return Ok(if files::write(&self.vault, p, theirs, Some(l))? { Resolved::Took(r.to_string()) } else { Resolved::Later });
                    }
                    if template == Some(t) {
                        return Ok(if self.put(ch, p, Some(r.to_string()), mine)? { Resolved::Gave(l.to_string()) } else { Resolved::Later });
                    }
                }
                let base_text = base.and_then(|h| self.store.object(h)).unwrap_or_default();
                if let Some(merged) = merge::merge3(&base_text, m, t) {
                    let h = files::hash(merged.as_bytes());
                    if !files::write(&self.vault, p, merged.as_bytes(), Some(l))? {
                        return Ok(Resolved::Later);
                    }
                    if !self.put(ch, p, Some(r.to_string()), merged.as_bytes())? {
                        // The other side changed again: what is here now is the merge,
                        // and the next sync sorts out the rest.
                        return Ok(Resolved::Later);
                    }
                    return Ok(Resolved::Merged(h));
                }
            }
        }
        // Both kept: the other device's version next to this one, on both devices.
        let copy = plan::conflict_name(p, their_name, taken);
        if !files::write(&self.vault, &copy, theirs, None)? {
            return Ok(Resolved::Later);
        }
        self.put(ch, &copy, None, theirs)?;
        if !self.put(ch, p, Some(r.to_string()), mine)? {
            return Ok(Resolved::Later);
        }
        Ok(Resolved::Both { copy, copy_hash: r.to_string(), kept: l.to_string() })
    }

    fn fetch(&self, ch: &mut Channel, path: &str, hash: &str) -> Result<Option<Vec<u8>>> {
        ch.send(&Req::Get { path: path.to_string(), hash: hash.to_string() })?;
        match ch.recv()? {
            Resp::Blob => {
                let bytes = ch.recv_bytes()?;
                Ok((files::hash(&bytes) == hash).then_some(bytes))
            }
            _ => Ok(None),
        }
    }

    fn put(&self, ch: &mut Channel, path: &str, expect: Option<String>, bytes: &[u8]) -> Result<bool> {
        ch.send(&Req::Put { path: path.to_string(), expect, hash: files::hash(bytes) })?;
        ch.send_bytes(bytes)?;
        Ok(matches!(ch.recv()?, Resp::Ok))
    }

    /// Answers another device's sync, one request at a time.
    fn serve(&self, ch: &mut Channel, peer: &Peer) -> Result<()> {
        let addr = ch.peer_addr();
        loop {
            let req: Req = ch.recv()?;
            match req {
                Req::Hello { name, port } => {
                    let addr = addr.map(|a| SocketAddr::new(a.ip(), port).to_string());
                    self.remember(&peer.id, Some(&name), addr.as_deref(), None);
                    let my_port = self.port.lock().unwrap().unwrap_or(PORT);
                    ch.send(&Resp::Hello { name: self.name(), port: my_port })?;
                }
                Req::Manifest => {
                    let files = files::manifest(&self.vault, &self.cache)?;
                    ch.send(&Resp::Manifest { files })?;
                }
                Req::Get { path, hash } => match files::read(&self.vault, &path, &hash) {
                    Ok(Some(bytes)) => {
                        ch.send(&Resp::Blob)?;
                        ch.send_bytes(&bytes)?;
                    }
                    _ => ch.send(&Resp::Missing)?,
                },
                Req::Put { path, expect, hash } => {
                    let bytes = ch.recv_bytes()?;
                    let ok = files::hash(&bytes) == hash && files::write(&self.vault, &path, &bytes, expect.as_deref()).unwrap_or(false);
                    ch.send(&if ok { Resp::Ok } else { Resp::Stale })?;
                }
                Req::Trash { path, expect } => {
                    let ok = files::trash(&self.vault, &path, &expect).unwrap_or(false);
                    ch.send(&if ok { Resp::Ok } else { Resp::Stale })?;
                }
                Req::Finish { base } => {
                    self.save_base(&peer.id, &base);
                    self.remember(&peer.id, None, None, Some(now_ms()));
                    ch.send(&Resp::Ok)?;
                }
                Req::Bye => {
                    // Free before answering: the other device may start its next sync at once.
                    self.busy.lock().unwrap().remove(&peer.id);
                    let _ = ch.send(&Resp::Ok);
                    return Ok(());
                }
            }
        }
    }

    /// Saves what both devices have now, with the text of each note for merging later.
    fn save_base(&self, peer: &str, base: &Hashes) {
        for (p, h) in base {
            if files::is_note(p) && !self.store.has_object(h) {
                if let Ok(Some(bytes)) = files::read(&self.vault, p, h) {
                    if let Ok(text) = String::from_utf8(bytes) {
                        let _ = self.store.put_object(h, &text);
                    }
                }
            }
        }
        let _ = self.store.save_base(peer, base);
        self.store.collect_garbage();
    }

    /// Updates what is known about a paired device.
    fn remember(&self, id: &str, name: Option<&str>, addr: Option<&str>, synced: Option<u64>) {
        let mut peers = self.peers.lock().unwrap();
        let Some(p) = peers.iter_mut().find(|p| p.id == id) else { return };
        let before = p.clone();
        if let Some(n) = name.filter(|n| !n.trim().is_empty()) {
            p.name = n.trim().chars().take(40).collect();
        }
        if let Some(a) = addr.filter(|a| !a.is_empty()) {
            p.addrs.retain(|x| x != a);
            p.addrs.insert(0, a.to_string());
            p.addrs.truncate(4);
        }
        if synced.is_some() {
            p.last_sync = synced;
        }
        if *p != before {
            let _ = self.store.save_peers(&peers);
        }
    }

    #[cfg(test)]
    fn port(&self) -> u16 {
        self.port.lock().unwrap().unwrap()
    }
}

enum Resolved {
    Merged(String),
    Took(String),
    Gave(String),
    Both { copy: String, copy_hash: String, kept: String },
    /// Something changed during the sync; the next one sorts it out.
    Later,
}

/// One sync with every paired device, for Android's background job. Uses the
/// running app's engine when there is one, else starts one just for this.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn sync_once(vault_root: std::path::PathBuf, data_dir: std::path::PathBuf) -> Result<usize> {
    if let Some(e) = Engine::running() {
        return Ok(e.sync_all());
    }
    let vault = Arc::new(Vault::open(vault_root)?);
    let mut engine = Engine::new(vault, data_dir, Box::new(|_| {}))?;
    // Nothing paired, or the person turned background sync off.
    if !engine.keeps_running() {
        return Ok(0);
    }
    if let Some(e) = Arc::get_mut(&mut engine) {
        e.listens = false;
    }
    engine.browse();
    // Give mDNS a moment to find the other devices; remembered addresses are tried anyway.
    std::thread::sleep(Duration::from_secs(3));
    let n = engine.sync_all();
    engine.stop();
    Ok(n)
}

#[cfg(test)]
mod tests;
