//! The sync engine: pairing, finding paired devices, and syncing with them.
//!
//! Devices pair once (a QR code, or a short code typed on the other device), find
//! each other on the network with mDNS (or at the address they were last reached
//! at, or the one in the QR code), and talk over an encrypted Noise connection only
//! paired devices can open. Each pair remembers what both had after their last
//! sync, so it can tell who changed what: one-sided changes are copied across,
//! renames are renamed, deletes go to the trash on the other side, and a note
//! changed on both is merged line by line or, if the same lines changed, kept twice
//! ("Plan (conflict · Pixel 7a · 2026-12-02 10.24).md") for the person to choose.

use super::files::{self, Folder, HashCache};
use super::merge;
use super::plan::{self, Action, Hashes, Moves, Side};
use super::state::{hex, id_of, unhex, Peer, Private, Settings, Store};
use super::wire::{self, Channel};
use crate::time::Stamp;
use crate::trash::Cleared;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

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

/// The AGENTS.md and CLAUDE.md every new folder starts with on the computer.
pub const AGENTS_MD: &str = include_str!("../../../templates/AGENTS.md");
pub const CLAUDE_MD: &str = include_str!("../../../templates/CLAUDE.md");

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
    Rename { from: String, to: String, expect: String },
    Finish {
        base: Hashes,
        #[serde(default)]
        conflicts: usize,
        /// What left the asking device's Trash lately (round 3; older versions leave it out).
        #[serde(default)]
        cleared: Vec<Cleared>,
    },
    Bye,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "camelCase")]
enum Resp {
    Hello { name: String, port: u16 },
    Manifest {
        files: Hashes,
        #[serde(default)]
        moves: Moves,
        #[serde(default)]
        tombs: Hashes,
        #[serde(default)]
        revived: Hashes,
        /// What left this device's Trash lately (round 3; older versions leave it out).
        #[serde(default)]
        cleared: Vec<Cleared>,
    },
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
    /// On a network sync can use (Wi-Fi or a cable; the phone tells the engine).
    pub network: bool,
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
    /// What the QR code says (the code, this device's addresses and fingerprint).
    pub text: String,
    /// This device's addresses, for typing in when the other can't find it.
    pub addrs: Vec<String>,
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
    /// The last try couldn't reach it at any address, or find it on the network.
    pub unreachable: bool,
}

/// How a sync with one device went.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    pub received: usize,
    pub sent: usize,
    pub renamed: usize,
    pub merged: usize,
    pub conflicts: usize,
    /// Items removed from this Trash because the other device cleared them from its own.
    pub cleared: usize,
}

/// What a pairing QR code says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairTarget {
    pub code: String,
    pub addrs: Vec<String>,
    /// The other device's fingerprint (its id): pairing fails if the device that
    /// answers has another key.
    pub fingerprint: Option<String>,
}

#[derive(Default)]
struct Live {
    online: bool,
    unreachable: bool,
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
    /// A sync kept both versions of this many notes (plan W3's one-time message).
    Conflicts(usize),
}

pub type Notify = Box<dyn Fn(Event) + Send + Sync>;

/// How an engine reaches the network.
#[derive(Clone, Debug)]
pub struct Options {
    /// The port to listen on (another one if taken).
    pub port: u16,
    /// Find devices with mDNS and announce this one. Off in tests (loopback only).
    pub mdns: bool,
    /// False for Android's background job, which only reaches out: the app (when it
    /// runs) is the one that answers.
    pub listens: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self { port: PORT, mdns: true, listens: true }
    }
}

pub struct Engine {
    folder: Mutex<Option<Folder>>,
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
    options: Options,
    network: AtomicBool,
    /// The person's UTC offset in minutes, for the time in a conflict copy's name.
    offset_min: AtomicI32,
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

/// A fresh pairing code: 8 characters a person can read out and type. It is the
/// one-time token of plan W8: it works once, for ten minutes.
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

/// Reads "shadownotes:pair?c=K7Q4M2XP&a=192.168.1.5:47821,10.0.0.4:47821&f=1a2b..." from a QR code.
pub fn parse_pairing(text: &str) -> Option<PairTarget> {
    let rest = text.trim().strip_prefix("shadownotes:pair?")?;
    let mut code = None;
    let mut addrs = Vec::new();
    let mut fingerprint = None;
    for pair in rest.split('&') {
        match pair.split_once('=') {
            Some(("c", c)) => code = Some(c.to_string()),
            Some(("a", a)) => addrs = a.split(',').filter(|s| !s.is_empty()).map(str::to_string).collect(),
            Some(("f", f)) if !f.is_empty() => fingerprint = Some(f.to_ascii_lowercase()),
            _ => {}
        }
    }
    Some(PairTarget { code: code?, addrs, fingerprint })
}

/// An address as a person types it: "192.168.1.5" gets the usual port.
pub fn with_port(addr: &str) -> String {
    let a = addr.trim();
    if a.parse::<SocketAddr>().is_ok() || a.rsplit_once(':').is_some_and(|(_, p)| p.parse::<u16>().is_ok()) {
        a.to_string()
    } else {
        format!("{a}:{PORT}")
    }
}

fn connect(addr: &str) -> Option<(TcpStream, SocketAddr)> {
    let sock = addr.to_socket_addrs().ok()?.next()?;
    let stream = TcpStream::connect_timeout(&sock, Duration::from_secs(3)).ok()?;
    Some((stream, sock))
}

/// "2026-12-02 10.24": the time in a conflict copy's name.
fn conflict_time(ms: i64, offset_min: i32) -> String {
    let (y, m, d, h, min) = Stamp { ms, offset_min }.local();
    format!("{y:04}-{m:02}-{d:02} {h:02}.{min:02}")
}

impl Engine {
    /// Sets up sync, remembering things in `private`. It has no notes folder until
    /// [`Engine::set_folder`], and nothing listens on the network until a device is
    /// paired or pairing starts.
    pub fn new(private: Box<dyn Private>, options: Options, notify: Notify) -> Result<Arc<Self>> {
        let store = Store::open(private);
        let identity = store.identity()?;
        let private = unhex(&identity.private).ok_or("bad key")?;
        let public = unhex(&identity.public).ok_or("bad key")?;
        let mut settings = store.settings();
        if settings.name.trim().is_empty() {
            settings.name = default_name();
        }
        Ok(Arc::new(Self {
            folder: Mutex::default(),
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
            options,
            network: AtomicBool::new(true),
            offset_min: AtomicI32::new(0),
            wake: (Mutex::default(), Condvar::new()),
            notify,
        }))
    }

    /// The notes folder to sync (None: none yet, or it went away). Changing it
    /// syncs soon.
    pub fn set_folder(&self, folder: Option<Folder>) {
        if let Some(f) = &folder {
            match self.store.use_folder(&f.key) {
                Ok(true) => eprintln!("shadow notes: another notes folder: sync starts afresh with it"),
                Ok(false) => {}
                Err(e) => eprintln!("shadow notes: sync can't note the notes folder: {e}"),
            }
        }
        self.cache.clear();
        *self.folder.lock().unwrap() = folder;
        self.poke();
    }

    fn folder(&self) -> Result<Folder> {
        self.folder.lock().unwrap().clone().ok_or_else(|| "no notes folder yet".to_string())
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
    pub fn running() -> Option<Arc<Engine>> {
        RUNNING.get().cloned()
    }

    pub fn id(&self) -> &str {
        &self.id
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

    /// The port it listens on, once it does.
    pub fn port(&self) -> Option<u16> {
        *self.port.lock().unwrap()
    }

    /// Whether the device is on a network sync can use. The phone tells the engine
    /// when Wi-Fi comes and goes; without it there is nothing to try, and the
    /// status says so.
    pub fn set_network(&self, on: bool) {
        if self.network.swap(on, Ordering::SeqCst) != on {
            self.changed();
            if on {
                self.poke();
            }
        }
    }

    pub fn set_offset(&self, minutes: i32) {
        self.offset_min.store(minutes, Ordering::Relaxed);
    }

    /// The app renamed or moved `from` to `to` (a folder if `is_dir`): written down so
    /// the other devices rename it too, even if it was edited as well (plan C4).
    pub fn renamed(&self, from: &str, to: &str, is_dir: bool) {
        let (from, to) = if is_dir { (format!("{from}/"), format!("{to}/")) } else { (from.to_string(), to.to_string()) };
        if let Err(e) = self.store.add_move(&from, &to, now_ms()) {
            eprintln!("shadow notes: sync can't note a rename: {e}");
        }
        self.poke();
    }

    /// Asks for a sync soon (something changed, or the person asked).
    pub fn poke(&self) {
        let (lock, cv) = &self.wake;
        lock.lock().unwrap().poked = true;
        cv.notify_all();
    }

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

    fn pairing_text(&self, code: &str, addrs: &[String]) -> String {
        format!("shadownotes:pair?c={}&a={}&f={}", wire::normalize_code(code), addrs.join(","), self.id)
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
            let text = self.pairing_text(&p.code, &addrs);
            PairingInfo { code: p.code.clone(), qr: qr_data_url(&text), text, addrs, expires_in: p.until.saturating_duration_since(Instant::now()).as_secs() }
        });
        Status {
            id: self.id.clone(),
            name: settings.name,
            background: settings.background,
            listening: port.is_some(),
            network: self.network.load(Ordering::SeqCst),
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
                        unreachable: l.is_some_and(|l| l.unreachable),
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
        let listener = TcpListener::bind(("0.0.0.0", self.options.port)).or_else(|_| TcpListener::bind(("0.0.0.0", 0)));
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

    /// Looks for the other devices on the network (mDNS), once. On Android the
    /// Kotlin side holds a multicast lock meanwhile (plan W8).
    fn browse(self: &Arc<Self>) {
        if !self.options.mdns || self.mdns.lock().unwrap().is_some() {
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

    /// Pairs with the device showing `code`: at `addrs` (from its QR code, or typed
    /// in), else as found on the network. With a `fingerprint` (from the QR code)
    /// only that device will do. Returns the other device's name.
    pub fn pair_join(self: &Arc<Self>, code: &str, addrs: &[String], fingerprint: Option<&str>) -> Result<String> {
        let code = wire::normalize_code(code);
        if code.len() != 8 {
            return Err("the code has 8 letters and numbers, like K7Q4-M2XP".into());
        }
        self.ensure_network();
        let mut tried = HashSet::new();
        let deadline = Instant::now() + Duration::from_secs(8);
        let mut last_error = None;
        loop {
            let mut candidates: Vec<String> = addrs.iter().map(|a| with_port(a)).collect();
            candidates.extend(self.hosts.lock().unwrap().iter().map(|a| a.to_string()));
            for addr in candidates {
                if !tried.insert(addr.clone()) {
                    continue;
                }
                match self.pair_with(&addr, &code, fingerprint) {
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

    fn pair_with(self: &Arc<Self>, addr: &str, code: &str, fingerprint: Option<&str>) -> Result<String> {
        let (stream, sock) = connect(addr).ok_or_else(|| format!("couldn't reach {addr}. Check you're on the same Wi-Fi"))?;
        let mut ch = Channel::connect(stream, &self.private, Some(code))?;
        if ch.remote_key == self.public {
            return Err("that's this device".into());
        }
        // The QR code named the device: a different key means a different device.
        if let Some(f) = fingerprint {
            if id_of(&ch.remote_key) != f {
                return Err("that isn't the device that showed the code".into());
            }
        }
        let Resp::Hello { name, port } = ch.recv().map_err(|_| "the code didn't match".to_string())? else {
            return Err("unexpected answer".into());
        };
        let my_port = self.port.lock().unwrap().unwrap_or(self.options.port);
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
                match result {
                    Ok(()) => {
                        let mut live = self.live.lock().unwrap();
                        let l = live.entry(peer.id.clone()).or_default();
                        l.online = true;
                        l.unreachable = false;
                        l.error = None;
                    }
                    Err(e) => eprintln!("shadow notes: sync with {} stopped: {e}", peer.name),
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
        let my_port = self.port.lock().unwrap().unwrap_or(self.options.port);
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
        if peers.is_empty() || self.folder.lock().unwrap().is_none() {
            return 0;
        }
        // No Wi-Fi: nothing to try (the status shows it).
        if !self.network.load(Ordering::SeqCst) {
            return 0;
        }
        if self.options.listens {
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
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.sync_inner(peer))).unwrap_or_else(|_| Err("sync stopped unexpectedly".into()));
        self.busy.lock().unwrap().remove(&peer.id);
        {
            let mut live = self.live.lock().unwrap();
            let l = live.entry(peer.id.clone()).or_default();
            match &result {
                Ok(_) => {
                    l.online = true;
                    l.unreachable = false;
                    l.error = None;
                }
                Err(e) if e == "unreachable" => {
                    l.online = false;
                    l.unreachable = true;
                    l.error = None;
                }
                Err(e) => l.error = Some(e.clone()),
            }
        }
        if let Ok(Some(r)) = &result {
            if r.conflicts > 0 {
                (self.notify)(Event::Conflicts(r.conflicts));
            }
        }
        self.changed();
        result
    }

    /// Opens a channel to `peer`: where mDNS saw it, where it was last reached. If
    /// none answers, looks on the network once more before giving up (plan W8).
    fn open_channel(&self, peer: &Peer) -> Result<(Channel, String)> {
        let key = unhex(&peer.key).ok_or("bad key")?;
        let mut tried = HashSet::new();
        let has_mdns = self.mdns.lock().unwrap().is_some();
        let deadline = Instant::now() + Duration::from_secs(if has_mdns { 4 } else { 0 });
        loop {
            let mut addrs: Vec<String> = self.live.lock().unwrap().get(&peer.id).map(|l| l.seen.iter().map(|a| a.to_string()).collect()).unwrap_or_default();
            for a in &peer.addrs {
                if !addrs.contains(a) {
                    addrs.push(a.clone());
                }
            }
            for addr in addrs {
                if !tried.insert(addr.clone()) {
                    continue;
                }
                let Some((stream, _)) = connect(&addr) else { continue };
                let Ok(ch) = Channel::connect(stream, &self.private, None) else { continue };
                if ch.remote_key != key {
                    continue;
                }
                return Ok((ch, addr));
            }
            if Instant::now() >= deadline {
                return Err("unreachable".into());
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    /// What this device tells the other about itself for a sync with `peer`: its
    /// files, its renames, its deletes (noting any new ones first) and what it
    /// brought back from the trash.
    fn sides(&self, folder: &Folder, peer: &str) -> Result<Mine> {
        let files = files::manifest(folder, &self.cache)?;
        let base = self.store.base(peer);
        let gone: Hashes = base.iter().filter(|(p, _)| !files.contains_key(*p)).map(|(p, h)| (p.clone(), h.clone())).collect();
        self.store.update_tombs(&gone, &files, now_ms())?;
        Ok(Mine { files, moves: self.store.moves(), tombs: self.store.tomb_hashes(), revived: self.store.revived_paths() })
    }

    fn sync_inner(&self, peer: &Peer) -> Result<Option<Report>> {
        let folder = self.folder()?;
        let (mut ch, addr) = self.open_channel(peer)?;
        let my_port = self.port.lock().unwrap().unwrap_or(self.options.port);
        ch.send(&Req::Hello { name: self.name(), port: my_port })?;
        let name = match ch.recv()? {
            Resp::Hello { name, .. } => name,
            Resp::Busy => return Ok(None),
            _ => return Err("unexpected answer".into()),
        };
        self.remember(&peer.id, Some(&name), Some(&addr), None);

        ch.send(&Req::Manifest)?;
        let Resp::Manifest { files: there, moves: their_moves, tombs: their_tombs, revived: their_revived, cleared: their_cleared } = ch.recv()? else { return Err("unexpected answer".into()) };
        let mine = self.sides(&folder, &peer.id)?;
        let here = mine.files.clone();
        let base = self.store.base(&peer.id);
        let (actions, base2) = plan::plan_with_base(
            Side { files: &mine.files, moves: &mine.moves, tombs: &mine.tombs, revived: &mine.revived },
            Side { files: &there, moves: &their_moves, tombs: &their_tombs, revived: &their_revived },
            &base,
        );
        // Both sides as they are after the renames, as the content actions see them.
        let (mut here2, mut there2) = (here.clone(), there.clone());
        let mut report = Report::default();
        let mut next = Hashes::new();
        let mut skip = HashSet::new();
        let keep_old = |next: &mut Hashes, p: &str| {
            if let Some(h) = base2.get(p) {
                next.insert(p.to_string(), h.clone());
            }
        };
        let now = now_ms() as i64;
        let when = conflict_time(now, self.offset_min.load(Ordering::Relaxed));
        let taken = |p: &str| here.contains_key(p) || there.contains_key(p);
        for action in actions {
            let p = action.path().to_string();
            if skip.contains(&p) {
                if let Some(h) = base.get(&p) {
                    next.insert(p, h.clone());
                }
                continue;
            }
            let (l, r) = (here2.get(&p).cloned(), there2.get(&p).cloned());
            // One file that fails (a name this device can't hold, a full disk) is
            // left for the next sync; the others go on.
            let outcome = (|| -> Result<()> {
                match &action {
                    Action::RenameThere { from, to } => {
                        let expect = there2.get(from).cloned().unwrap_or_default();
                        ch.send(&Req::Rename { from: from.clone(), to: to.clone(), expect })?;
                        if matches!(ch.recv()?, Resp::Ok) {
                            report.renamed += 1;
                            if let Some(h) = there2.remove(from) {
                                there2.insert(to.clone(), h);
                            }
                        } else {
                            skip.insert(to.clone());
                            keep_old(&mut next, from);
                        }
                    }
                    Action::RenameHere { from, to } => {
                        let expect = here2.get(from).cloned().unwrap_or_default();
                        if file(files::rename(&folder, from, to, &expect))? {
                            report.renamed += 1;
                            let _ = self.store.add_move(from, to, now as u64);
                            if let Some(h) = here2.remove(from) {
                                here2.insert(to.clone(), h);
                            }
                        } else {
                            skip.insert(to.clone());
                            keep_old(&mut next, from);
                        }
                    }
                    Action::Same(_) => {
                        next.insert(p.clone(), l.clone().unwrap_or_default());
                    }
                    Action::Pull(_) => {
                        let r = r.clone().unwrap_or_default();
                        // A folder has nothing to fetch: it is just made here.
                        let got = if files::is_dir(&p) { Some(Vec::new()) } else { self.fetch(&mut ch, &p, &r)? };
                        match got {
                            Some(bytes) if file(files::write(&folder, &p, &bytes, l.as_deref()))? => {
                                report.received += 1;
                                next.insert(p.clone(), r);
                            }
                            _ => keep_old(&mut next, &p),
                        }
                    }
                    Action::Push(_) => {
                        let l = l.clone().unwrap_or_default();
                        match file(files::read(&folder, &p, &l))? {
                            Some(bytes) if self.put(&mut ch, &p, r.clone(), &bytes)? => {
                                report.sent += 1;
                                next.insert(p.clone(), l);
                            }
                            _ => keep_old(&mut next, &p),
                        }
                    }
                    Action::TrashHere(_) => {
                        let l = l.clone().unwrap_or_default();
                        if file(files::trash(&folder, &p, &l, now))? {
                            report.received += 1;
                            let _ = self.store.update_tombs(&[(p.clone(), l)].into_iter().collect(), &Hashes::new(), now as u64);
                        } else {
                            keep_old(&mut next, &p);
                        }
                    }
                    Action::TrashThere(_) => {
                        ch.send(&Req::Trash { path: p.clone(), expect: r.clone().unwrap_or_default() })?;
                        match ch.recv()? {
                            Resp::Ok => report.sent += 1,
                            _ => keep_old(&mut next, &p),
                        }
                    }
                    Action::Both(_) => {
                        let (l, r) = (l.clone().unwrap_or_default(), r.clone().unwrap_or_default());
                        let Some(theirs) = self.fetch(&mut ch, &p, &r)? else {
                            keep_old(&mut next, &p);
                            return Ok(());
                        };
                        let Some(mine) = file(files::read(&folder, &p, &l))? else {
                            keep_old(&mut next, &p);
                            return Ok(());
                        };
                        let both = Both { p: &p, l: &l, r: &r, mine: &mine, theirs: &theirs, base: base2.get(&p), their_name: &name, when: &when };
                        match self.resolve_both(&folder, &mut ch, both, &taken)? {
                            Resolved::Merged(h) => {
                                report.merged += 1;
                                next.insert(p.clone(), h);
                            }
                            Resolved::Took(h) => {
                                report.received += 1;
                                next.insert(p.clone(), h);
                            }
                            Resolved::Gave(h) => {
                                report.sent += 1;
                                next.insert(p.clone(), h);
                            }
                            Resolved::Both { copy, copy_hash, kept } => {
                                report.conflicts += 1;
                                next.insert(p.clone(), kept);
                                next.insert(copy, copy_hash);
                            }
                            Resolved::Later => keep_old(&mut next, &p),
                        }
                    }
                }
                Ok(())
            })();
            if let Err(e) = outcome {
                // A broken connection ends the sync; anything else skips one file.
                if ch_broken(&e) {
                    return Err(e);
                }
                eprintln!("shadow notes: sync left {p} for next time: {e}");
                keep_old(&mut next, &p);
            }
        }
        // The Trash: what they cleared goes from here too, then they hear what this one cleared.
        report.cleared = files::apply_cleared(&folder, &their_cleared, now_ms() as i64).unwrap_or_else(|e| {
            eprintln!("shadow notes: sync couldn't tidy the Trash: {e}");
            0
        });
        ch.send(&Req::Finish { base: next.clone(), conflicts: report.conflicts, cleared: files::cleared(&folder, now_ms() as i64) })?;
        let Resp::Ok = ch.recv()? else { return Err("the other device didn't finish".into()) };
        // Wait for the other side to let go, so a sync straight after this one isn't turned away as busy.
        if ch.send(&Req::Bye).is_ok() {
            let _ = ch.recv::<Resp>();
        }
        self.save_base(&folder, &peer.id, &next);
        self.remember(&peer.id, None, None, Some(now_ms()));
        Ok(Some(report))
    }

    fn resolve_both(&self, folder: &Folder, ch: &mut Channel, b: Both, taken: &dyn Fn(&str) -> bool) -> Result<Resolved> {
        let Both { p, l, r, mine, theirs, base, their_name, when } = b;
        if files::is_note(p) {
            if let (Ok(m), Ok(t)) = (std::str::from_utf8(mine), std::str::from_utf8(theirs)) {
                // The AGENTS.md and CLAUDE.md every new folder starts with give way to
                // the ones the person (or an agent) wrote.
                if base.is_none() {
                    let template = match p {
                        "AGENTS.md" => Some(AGENTS_MD),
                        "CLAUDE.md" => Some(CLAUDE_MD),
                        _ => None,
                    };
                    if template == Some(m) {
                        return Ok(if file(files::write(folder, p, theirs, Some(l)))? { Resolved::Took(r.to_string()) } else { Resolved::Later });
                    }
                    if template == Some(t) {
                        return Ok(if self.put(ch, p, Some(r.to_string()), mine)? { Resolved::Gave(l.to_string()) } else { Resolved::Later });
                    }
                }
                let base_text = base.and_then(|h| self.store.object(h)).unwrap_or_default();
                if let Some(merged) = merge::merge3(&base_text, m, t) {
                    let h = files::hash(merged.as_bytes());
                    if !file(files::write(folder, p, merged.as_bytes(), Some(l)))? {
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
        // Never a conflict copy of a conflict copy (plan W3): this device's version
        // wins, and the other's goes to the trash there, where it can be restored.
        if plan::is_conflict_copy(p) {
            ch.send(&Req::Trash { path: p.to_string(), expect: r.to_string() })?;
            if !matches!(ch.recv()?, Resp::Ok) {
                return Ok(Resolved::Later);
            }
            return Ok(if self.put(ch, p, None, mine)? { Resolved::Gave(l.to_string()) } else { Resolved::Later });
        }
        // Both kept: the other device's version next to this one, on both devices.
        let copy = plan::conflict_name(p, their_name, when, taken);
        if !file(files::write(folder, &copy, theirs, None))? {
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
        let folder = self.folder();
        let now = || now_ms() as i64;
        loop {
            let req: Req = ch.recv()?;
            match req {
                Req::Hello { name, port } => {
                    let addr = addr.map(|a| SocketAddr::new(a.ip(), port).to_string());
                    self.remember(&peer.id, Some(&name), addr.as_deref(), None);
                    let my_port = self.port.lock().unwrap().unwrap_or(self.options.port);
                    // No notes folder (the phone app before its folder opened): try later.
                    if folder.is_err() {
                        ch.send(&Resp::Busy)?;
                        self.busy.lock().unwrap().remove(&peer.id);
                        return Ok(());
                    }
                    ch.send(&Resp::Hello { name: self.name(), port: my_port })?;
                }
                Req::Manifest => {
                    let m = self.sides(folder.as_ref().map_err(|e| e.clone())?, &peer.id)?;
                    let cleared = folder.as_ref().map(|f| files::cleared(f, now())).unwrap_or_default();
                    ch.send(&Resp::Manifest { files: m.files, moves: m.moves, tombs: m.tombs, revived: m.revived, cleared })?;
                }
                Req::Get { path, hash } => match folder.as_ref().map(|f| files::read(f, &path, &hash)) {
                    Ok(Ok(Some(bytes))) => {
                        ch.send(&Resp::Blob)?;
                        ch.send_bytes(&bytes)?;
                    }
                    _ => ch.send(&Resp::Missing)?,
                },
                Req::Put { path, expect, hash } => {
                    let bytes = ch.recv_bytes()?;
                    let ok = files::hash(&bytes) == hash && folder.as_ref().is_ok_and(|f| files::write(f, &path, &bytes, expect.as_deref()).unwrap_or(false));
                    ch.send(&if ok { Resp::Ok } else { Resp::Stale })?;
                }
                Req::Trash { path, expect } => {
                    let ok = folder.as_ref().is_ok_and(|f| files::trash(f, &path, &expect, now()).unwrap_or(false));
                    if ok {
                        let _ = self.store.update_tombs(&[(path, expect)].into_iter().collect(), &Hashes::new(), now() as u64);
                    }
                    ch.send(&if ok { Resp::Ok } else { Resp::Stale })?;
                }
                Req::Rename { from, to, expect } => {
                    let ok = folder.as_ref().is_ok_and(|f| files::rename(f, &from, &to, &expect).unwrap_or(false));
                    if ok {
                        let _ = self.store.add_move(&from, &to, now() as u64);
                    }
                    ch.send(&if ok { Resp::Ok } else { Resp::Stale })?;
                }
                Req::Finish { base, conflicts, cleared } => {
                    if let Ok(f) = &folder {
                        self.save_base(f, &peer.id, &base);
                        if let Err(e) = files::apply_cleared(f, &cleared, now()) {
                            eprintln!("shadow notes: sync couldn't tidy the Trash: {e}");
                        }
                    }
                    self.remember(&peer.id, None, None, Some(now_ms()));
                    ch.send(&Resp::Ok)?;
                    if conflicts > 0 {
                        (self.notify)(Event::Conflicts(conflicts));
                    }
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
    fn save_base(&self, folder: &Folder, peer: &str, base: &Hashes) {
        for (p, h) in base {
            if files::is_note(p) && !self.store.has_object(h) {
                if let Ok(Some(bytes)) = files::read(folder, p, h) {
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

    /// The paired devices, as remembered.
    pub fn peers(&self) -> Vec<Peer> {
        self.peers.lock().unwrap().clone()
    }
}

/// Marks an error as one with a file here (not the connection): the sync goes on
/// without that file.
fn file<T>(r: Result<T>) -> Result<T> {
    r.map_err(|e| format!("{FILE_ERROR}{e}"))
}

const FILE_ERROR: &str = "file: ";

/// Errors from the connection itself, after which nothing more can be said.
fn ch_broken(e: &str) -> bool {
    !e.starts_with(FILE_ERROR)
}

struct Mine {
    files: Hashes,
    moves: Moves,
    tombs: Hashes,
    revived: Hashes,
}

struct Both<'a> {
    p: &'a str,
    l: &'a str,
    r: &'a str,
    mine: &'a [u8],
    theirs: &'a [u8],
    base: Option<&'a String>,
    their_name: &'a str,
    when: &'a str,
}

enum Resolved {
    Merged(String),
    Took(String),
    Gave(String),
    Both { copy: String, copy_hash: String, kept: String },
    /// Something changed during the sync; the next one sorts it out.
    Later,
}

/// One sync with every paired device, for Android's background job (about every
/// 15 minutes on Wi-Fi). Uses the running app's engine when there is one, else
/// starts one just for this, which doesn't listen.
pub fn sync_once(folder: Folder, private: Box<dyn Private>) -> Result<usize> {
    if let Some(e) = Engine::running() {
        return Ok(e.sync_all());
    }
    let engine = Engine::new(private, Options { listens: false, ..Options::default() }, Box::new(|_| {}))?;
    // Nothing paired, or the person turned background sync off.
    if !engine.keeps_running() {
        return Ok(0);
    }
    if engine.store.use_folder(&folder.key).unwrap_or(false) {
        eprintln!("shadow notes: another notes folder: sync starts afresh with it");
    }
    *engine.folder.lock().unwrap() = Some(folder);
    engine.browse();
    // Give mDNS a moment to find the other devices; remembered addresses are tried anyway.
    std::thread::sleep(Duration::from_secs(3));
    let n = engine.sync_all();
    engine.stop();
    Ok(n)
}

#[cfg(test)]
mod older_versions {
    use super::*;

    #[test]
    fn messages_without_the_trash_list_still_read() {
        // What shadow notes 1.3.0 sends: no `cleared`.
        let m: Resp = serde_json::from_str(r#"{"t":"manifest","files":{"a.md":"x"},"moves":{},"tombs":{},"revived":{}}"#).unwrap();
        assert!(matches!(m, Resp::Manifest { cleared, .. } if cleared.is_empty()));
        let f: Req = serde_json::from_str(r#"{"t":"finish","base":{},"conflicts":0}"#).unwrap();
        assert!(matches!(f, Req::Finish { cleared, .. } if cleared.is_empty()));
        // And what this version sends, an older one reads (unknown fields are skipped).
        let new = serde_json::to_string(&Req::Finish { base: Hashes::new(), conflicts: 0, cleared: vec![Cleared { path: "a.md".into(), hash: "h".into(), ms: 1 }] }).unwrap();
        #[derive(Deserialize)]
        #[serde(tag = "t", rename_all = "camelCase")]
        enum Old {
            #[allow(dead_code)]
            Finish { base: Hashes, conflicts: usize },
        }
        assert!(serde_json::from_str::<Old>(&new).is_ok(), "{new}");
    }
}
