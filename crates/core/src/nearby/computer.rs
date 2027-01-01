//! The computer's side: it tells the account where it is, listens for the phone, and answers what the phone asks. It
//! never starts anything itself; the phone, which comes and goes, decides what is copied.

use std::net::{IpAddr, Ipv4Addr, TcpListener};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, ensure};
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use nuzky_account::{Kind, Presence, Status};

use super::wire::{self, Wire};
use super::{Answer, Ask, Copying, Holder, Listed, Mine, Nearby, There, Whole, carry, left, now_ms};

/// The account is told again where the computer is, so a phone finds it after months.
const ANNOUNCE: Duration = Duration::from_secs(30 * 60);
const LOOK: Duration = Duration::from_secs(1);
const ADDRESSES: Duration = Duration::from_secs(15);
/// After a failure the account is asked again.
const AGAIN: Duration = Duration::from_secs(30);
/// An unknown key asks the account for new devices at most this often.
const UNKNOWN: Duration = Duration::from_secs(3);
const MAX_CONNECTIONS: usize = 16;
/// A phone that went away gives up the project it edited after this long.
const LET_GO: Duration = Duration::from_secs(5);
/// A phone that is here but does not give a project back in this time loses it.
const GIVE_BACK: Duration = Duration::from_secs(4);
/// The largest picture of a card a phone may send.
const MAX_POSTER: usize = 4 << 20;

/// This computer's addresses in private networks.
fn addresses() -> Vec<String> {
    let private = |ip: &Ipv4Addr| {
        let shared = ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1]);
        ip.is_private() || ip.is_link_local() || shared
    };
    let mut found: Vec<Ipv4Addr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|interface| !interface.is_loopback())
        .filter_map(|interface| match interface.ip() {
            IpAddr::V4(ip) => Some(ip),
            IpAddr::V6(_) => None,
        })
        .filter(private)
        .collect();
    found.sort_by_key(|ip| (!ip.is_private(), *ip));
    found.dedup();
    found.truncate(8);
    found.iter().map(ToString::to_string).collect()
}

pub(super) fn run(nearby: &Arc<Nearby>) {
    let mut port = None;
    let mut told: Option<(Vec<String>, Instant)> = None;
    let mut look = Instant::now();
    let mut now_at = addresses();
    let mut failed: Option<Instant> = None;
    let mut news = 0;
    loop {
        if look.elapsed() >= ADDRESSES {
            look = Instant::now();
            now_at = addresses();
        }
        let signed_in = nearby.live.lock().unwrap().signed_in;
        let stale = !signed_in || told.as_ref().is_none_or(|(at, when)| *at != now_at || when.elapsed() >= ANNOUNCE);
        let count = nearby.news();
        let nudged = count != news;
        news = count;
        let due = failed.is_none_or(|at| at.elapsed() >= AGAIN) || nudged;
        if stale && due && (nudged || signed_in || told.is_none() || failed.is_some()) {
            match announce(nearby, &now_at, &mut port) {
                Ok(true) => {
                    told = Some((now_at.clone(), Instant::now()));
                    failed = None;
                }
                Ok(false) => {
                    told = Some((Vec::new(), Instant::now()));
                    failed = None;
                }
                Err(error) => {
                    log::warn!("Telling the Nuzky account where this computer is failed: {error:#}");
                    failed = Some(Instant::now());
                }
            }
        }
        nearby.let_go();
        nearby.wait(news, LOOK);
    }
}

/// Opens the port phones reach this computer at. Windows asks the person about the network as soon as one opens, and a
/// refusal closes Nuzky to phones for good, so it opens only once somebody is signed in.
fn open_port(nearby: &Arc<Nearby>) -> Result<u16> {
    let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).context("Phones cannot reach this computer")?;
    let port = listener.local_addr()?.port();
    let nearby = nearby.clone();
    std::thread::Builder::new().name("nearby-listen".into()).spawn(move || listen(&nearby, &listener))?;
    Ok(port)
}

fn announce(nearby: &Arc<Nearby>, addresses: &[String], opened: &mut Option<u16>) -> Result<bool> {
    if nearby.leaving.load(Ordering::Acquire) {
        return Ok(false);
    }
    if !matches!(nearby.place.account().status(false)?, Status::SignedIn { .. }) {
        nearby.signed_out();
        return Ok(false);
    }
    let port = match *opened {
        Some(port) => port,
        None => *opened.insert(open_port(nearby)?),
    };
    let presence = Presence {
        name: crate::sync::computer().chars().take(80).collect(),
        kind: Kind::Computer,
        key: nearby.me.fingerprint.clone(),
        addresses: addresses.to_vec(),
        port,
    };
    if !nearby.place.account().announce(&presence)? {
        nearby.signed_out();
        return Ok(false);
    }
    nearby.meet()
}

fn listen(nearby: &Arc<Nearby>, listener: &TcpListener) {
    let asked = Arc::new(std::sync::Mutex::new(None::<Instant>));
    let knows = nearby.clone();
    let known = move |key: &str| {
        let named = || {
            let live = knows.live.lock().unwrap();
            live.signed_in && live.devices.iter().any(|device| device.kind == Kind::Phone && device.key == key)
        };
        if named() {
            return true;
        }
        let mut asked = asked.lock().unwrap();
        if !knows.live.lock().unwrap().signed_in || asked.is_some_and(|at| at.elapsed() < UNKNOWN) {
            return false;
        }
        *asked = Some(Instant::now());
        // The phone may have joined the account a moment ago.
        knows.meet().is_ok_and(|signed_in| signed_in) && named()
    };
    let config = match wire::server(&nearby.me, known) {
        Ok(config) => config,
        Err(error) => return log::error!("Phones cannot reach this computer: {error:#}"),
    };
    let connections = Arc::new(());
    for stream in listener.incoming() {
        let Ok(stream) = stream else {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        };
        if Arc::strong_count(&connections) > MAX_CONNECTIONS || !nearby.live.lock().unwrap().signed_in {
            continue;
        }
        let (nearby, config, held) = (nearby.clone(), config.clone(), connections.clone());
        let spawned = std::thread::Builder::new().name("nearby-phone".into()).spawn(move || {
            let _held = held;
            match Wire::accept(stream, config) {
                Ok(wire) => serve(&nearby, wire),
                Err(error) => log::info!("A connection from the network was turned away: {error:#}"),
            }
        });
        if let Err(error) = spawned {
            log::warn!("Cannot answer a phone: {error}");
        }
    }
}

struct Phone {
    id: String,
    name: String,
    /// It knows projects of teams.
    teams: bool,
}

fn serve(nearby: &Nearby, mut wire: Wire) {
    let device = {
        let live = nearby.live.lock().unwrap();
        live.devices.iter().find(|device| device.key == wire.peer).cloned()
    };
    let Some(device) = device else { return };
    let key = wire.peer.clone();
    // The phone left the account, or this computer did.
    let gone = || {
        let live = nearby.live.lock().unwrap();
        !live.signed_in || !live.devices.iter().any(|device| device.key == key)
    };
    let hello = wire.receive::<Ask>(&gone).and_then(|ask| {
        let Ask::Hello { id, name, bulk, teams } = ask else { anyhow::bail!("the phone did not say who it is") };
        ensure!(id == device.id, "the phone says it is another device");
        wire.send(&if teams { Answer::Hello { teams: true } } else { Answer::Done })?;
        Ok((Phone { id, name: name.chars().take(80).collect(), teams }, bulk))
    });
    let (phone, bulk) = match hello {
        Ok(hello) => hello,
        Err(error) => return log::info!("A phone went away: {error:#}"),
    };
    if !bulk {
        nearby.arrived(&phone.id);
    }
    let ended = loop {
        let answered = wire.receive::<Ask>(&gone).and_then(|ask| nearby.answer(&mut wire, &phone, ask, &gone));
        if let Err(error) = answered {
            break error;
        }
    };
    log::info!("{} went away: {ended:#}", phone.name);
    if bulk {
        let mut live = nearby.live.lock().unwrap();
        live.copying = None;
        drop(live);
        nearby.tell();
    } else {
        nearby.left(&phone.id);
        // It may have signed out, which takes it off the list.
        nearby.meet().ok();
        for holder in nearby.live.lock().unwrap().holders.values_mut().filter(|holder| holder.device == phone.id) {
            holder.lost = Some(Instant::now());
        }
    }
}

impl Nearby {
    fn answer(&self, wire: &mut Wire, phone: &Phone, ask: Ask, gone: &dyn Fn() -> bool) -> Result<()> {
        let answer = match ask {
            Ask::Hello { .. } => anyhow::bail!("the phone said hello twice"),
            Ask::Look { seen, open, busy } => Ok(self.look(phone, &seen, open, busy)),
            Ask::Read { id } => Ok(self.read(phone, &id)),
            Ask::Poster { id } => Ok(Answer::Poster { png: self.poster_of(&id) }),
            Ask::File { key, from, whole } => return self.give_file(wire, phone, &key, from, &whole, gone),
            Ask::Offer { project, parts, poster } => self.offered(phone, project, &parts, poster),
            Ask::Take { part, from, whole } => return self.take_file(wire, phone, &part, from, &whole, gone),
            Ask::Write { id, body, base, modified_ms } => self.written(phone, &id, body, base, modified_ms),
            Ask::Trash { id, base } => self.trashed(phone, &id, &base),
            Ask::Edit { id, seen } => Ok(self.edit(phone, &id, seen.as_deref())),
            Ask::Give { id } => {
                self.taken_back(&id);
                Ok(Answer::Done)
            }
        };
        wire.send(&answer.unwrap_or_else(|error| {
            log::warn!("What {} asked failed: {error:#}", phone.name);
            Answer::No { why: format!("{error:#}") }
        }))
    }

    fn look(&self, phone: &Phone, seen: &str, open: Option<String>, busy: bool) -> Answer {
        let released: Vec<String> = {
            let mut live = self.live.lock().unwrap();
            for holder in live.holders.values_mut().filter(|holder| holder.device == phone.id) {
                holder.lost = None;
                holder.busy = busy;
            }
            let theirs = live.holders.iter().filter(|(_, holder)| holder.device == phone.id);
            theirs.map(|(id, _)| id.clone()).filter(|id| open.as_ref() != Some(id)).collect()
        };
        for id in released {
            self.taken_back(&id);
        }
        let projects: Vec<Listed> = self.mine().iter().map(|mine| Self::listed_for(mine, phone.teams)).collect();
        let deleted: Vec<String> = {
            let state = self.state.lock().unwrap();
            state.gone.keys().filter(|id| !projects.iter().any(|project| project.id == **id)).cloned().collect()
        };
        let wanted = {
            let live = self.live.lock().unwrap();
            let held = |id: &String| live.holders.get(id).is_some_and(|holder| holder.device == phone.id);
            live.wanted.as_ref().map(|(id, _)| id.clone()).filter(held)
        };
        let version = serde_json::to_string(&(&projects, &deleted)).unwrap_or_default();
        let version = format!("{:x}", nuzky_session::hash::of(version.as_bytes()));
        if version == seen { Answer::Same { wanted } } else { Answer::There { version, projects, deleted, wanted } }
    }

    fn find(&self, id: &str) -> Option<Mine> {
        self.mine().into_iter().find(|mine| mine.id == id)
    }

    fn read(&self, phone: &Phone, id: &str) -> Answer {
        match self.find(id).filter(|mine| phone.teams || !mine.team) {
            Some(mine) => Answer::Project {
                project: Self::listed(&mine),
                body: mine.carried.body.clone(),
                parts: mine.carried.at_hand(),
            },
            None => Answer::Changed,
        }
    }

    fn poster_of(&self, id: &str) -> Option<String> {
        let path = self.find(id)?.path;
        let picture = self.place.library().poster_picture(&path).ok()??;
        Some(BASE64_STANDARD.encode(picture.png))
    }

    /// Only a file of a project the phone sees listed is given, never one it names by a path.
    fn give_file(
        &self,
        wire: &mut Wire,
        phone: &Phone,
        key: &str,
        from: u64,
        whole: &Whole,
        gone: &dyn Fn() -> bool,
    ) -> Result<()> {
        let found = self.live.lock().unwrap().carried.values().find_map(|(_, carried, _)| {
            let part = carried.parts.iter().find(|part| part.key == key)?;
            Some((carried.sources.get(key).filter(|path| path.is_file())?.clone(), part.bytes))
        });
        let paused = self.live.lock().unwrap().paused;
        let Some((path, bytes)) = found.filter(|(path, bytes)| {
            !paused && from <= *bytes && path.metadata().is_ok_and(|meta| meta.len() == *bytes)
        }) else {
            return wire.send(&Answer::No { why: if paused { "PAUSED" } else { "MEDIA_GONE" }.into() });
        };
        wire.send(&Answer::Bytes { count: bytes - from })?;
        self.show_copying(whole.copying(&phone.name, true));
        let started = Instant::now();
        let mut went = 0;
        let stopped = || gone() || self.stop_copying.load(Ordering::Relaxed);
        Self::send_file(wire, &path, from, bytes - from, &stopped, &mut |sent| {
            went += sent;
            self.progress(whole.done + went, left(started, went, whole.total.saturating_sub(whole.done + went)));
        })?;
        Ok(())
    }

    pub(super) fn show_copying(&self, copying: Copying) {
        self.live.lock().unwrap().copying = Some(copying);
        self.tell_progress();
    }

    pub(super) fn progress(&self, done: u64, seconds_left: Option<u64>) {
        if let Some(copying) = &mut self.live.lock().unwrap().copying {
            copying.done = done;
            copying.seconds_left = seconds_left;
        }
        self.tell_progress();
    }

    fn offered(&self, phone: &Phone, project: Listed, parts: &[carry::Part], poster: Option<String>) -> Result<Answer> {
        ensure!(carry::is_id(&project.id), "INVALID_PROJECT: the project has no proper name");
        ensure!(parts.iter().all(|part| carry::is_key(&part.key)), "INVALID_PROJECT: a file has no proper name");
        ensure!(!self.live.lock().unwrap().paused, "PAUSED: the person stopped copying");
        self.live.lock().unwrap().offers.insert((phone.id.clone(), project.id.clone()), parts.to_vec());
        let missing = self.missing(parts);
        if missing.is_empty() {
            return Ok(Answer::Need { files: Vec::new() });
        }
        let bytes = missing.iter().map(|(part, there)| part.bytes.saturating_sub(*there)).sum();
        if !self.room_for(bytes) {
            self.say(Some(super::words(&anyhow::anyhow!("FULL_HERE: no room"))));
            anyhow::bail!("FULL_THERE: no room for {bytes} bytes");
        }
        let new = self.find(&project.id).is_none();
        {
            let mut live = self.live.lock().unwrap();
            let picture = poster.filter(|png| png.len() <= MAX_POSTER);
            if let Some(png) = picture.and_then(|png| BASE64_STANDARD.decode(png).ok()) {
                live.posters.insert(project.id.clone(), (project.hash.clone(), png));
            }
            let waiting = live.there.entry(phone.id.clone()).or_default();
            waiting.retain(|there| there.id != project.id);
            if new {
                waiting.push(there(&project, &phone.name, true));
            }
        }
        self.tell();
        Ok(Answer::Need { files: missing.into_iter().map(|(part, there)| (part.key, there)).collect() })
    }

    fn take_file(
        &self,
        wire: &mut Wire,
        phone: &Phone,
        part: &carry::Part,
        from: u64,
        whole: &Whole,
        gone: &dyn Fn() -> bool,
    ) -> Result<()> {
        let offered = {
            let live = self.live.lock().unwrap();
            live.offers.iter().any(|((from, _), parts)| *from == phone.id && parts.contains(part))
        };
        ensure!(offered, "the phone sends a file of no project it offered");
        self.show_copying(whole.copying(&phone.name, false));
        let started = Instant::now();
        let mut came = 0;
        let stopped = || gone() || self.stop_copying.load(Ordering::Relaxed);
        self.store_file(wire, part, from, &stopped, &mut |bytes| {
            came += bytes;
            self.progress(whole.done + came, left(started, came, whole.total.saturating_sub(whole.done + came)));
        })?;
        wire.send(&Answer::Done)
    }

    fn written(
        &self,
        phone: &Phone,
        id: &str,
        body: serde_json::Value,
        base: Option<String>,
        modified_ms: u64,
    ) -> Result<Answer> {
        let parts = {
            let live = self.live.lock().unwrap();
            live.offers.get(&(phone.id.clone(), id.to_owned())).cloned().unwrap_or_default()
        };
        let hash = self.receive(id, body, &parts, base.as_deref(), modified_ms, &phone.name)?;
        {
            let mut live = self.live.lock().unwrap();
            live.offers.remove(&(phone.id.clone(), id.to_owned()));
            live.posters.remove(id);
            if let Some(waiting) = live.there.get_mut(&phone.id) {
                waiting.retain(|there| there.id != id);
            }
            if live.copying.as_ref().is_some_and(|copying| copying.id == id) {
                live.copying = None;
            }
        }
        self.say(None);
        self.tell();
        let Some(hash) = hash else { return Ok(Answer::Changed) };
        // The phone's side of what both agreed on; the computer remembers that the phone has it.
        self.agree(&phone.id, id, &hash, &hash);
        Ok(Answer::Written { hash })
    }

    fn trashed(&self, phone: &Phone, id: &str, base: &str) -> Result<Answer> {
        let Some(mine) = self.find(id) else { return Ok(Answer::Done) };
        if mine.carried.hash != base || mine.busy {
            return Ok(Answer::Changed);
        }
        self.trash_for(&phone.id, id, &mine.path)?;
        Ok(Answer::Done)
    }

    fn edit(&self, phone: &Phone, id: &str, seen: Option<&str>) -> Answer {
        let Some(mine) = self.find(id) else {
            // The phone has a project the computer does not; nobody edits it here.
            return Answer::Edit { granted: true, hash: None };
        };
        let hash = mine.carried.hash.clone();
        let refused = mine.busy || (mine.team && !phone.teams) || seen.is_some_and(|seen| seen != hash);
        if refused {
            return Answer::Edit { granted: false, hash: Some(hash) };
        }
        if let Some(host) = self.open_here(id)
            && let Err(error) = host.session.lend(Some(&phone.name))
        {
            log::info!("The phone cannot take over the project: {error:#}");
            return Answer::Edit { granted: false, hash: Some(hash) };
        }
        let mut live = self.live.lock().unwrap();
        live.wanted.take_if(|(wanted, _)| wanted == id);
        let holder = Holder { device: phone.id.clone(), name: phone.name.clone(), lost: None, busy: false };
        live.holders.insert(id.to_owned(), holder);
        Answer::Edit { granted: true, hash: Some(hash) }
    }

    fn open_here(&self, id: &str) -> Option<Arc<nuzky_session::host::Host>> {
        self.place.open().filter(|host| carry::id_of(&host.session.path()) == id)
    }

    /// The computer edits the project again.
    pub(super) fn taken_back(&self, id: &str) {
        {
            let mut live = self.live.lock().unwrap();
            live.holders.remove(id);
            live.wanted.take_if(|(wanted, _)| wanted == id);
        }
        if let Some(host) = self.open_here(id)
            && let Err(error) = host.session.lend(None)
        {
            log::warn!("Taking a project back from the phone failed: {error:#}");
        }
    }

    /// Takes projects back from phones that are gone or do not answer.
    fn let_go(&self) {
        let over: Vec<String> = {
            let live = self.live.lock().unwrap();
            let lost = live.holders.iter().filter(|(_, h)| h.lost.is_some_and(|at| at.elapsed() >= LET_GO));
            let waits = |id: &String| live.holders.get(id).is_some_and(|holder| holder.busy && holder.lost.is_none());
            let late = live.wanted.iter().filter(|(id, since)| since.elapsed() >= GIVE_BACK && !waits(id));
            let late = late.map(|(id, _)| id.clone());
            lost.map(|(id, _)| id.clone()).chain(late).collect()
        };
        for id in over {
            self.taken_back(&id);
        }
    }

    /// The person edits the open project here again, which the phone gives back with its last edits when it is here.
    pub fn edit_here(&self) {
        let Some(host) = self.place.open() else { return };
        let id = carry::id_of(&host.session.path());
        if self.kind == Kind::Phone {
            return self.phone_edits(&id);
        }
        let here = {
            let mut live = self.live.lock().unwrap();
            let device = live.holders.get(&id).map(|holder| holder.device.clone());
            let here = device.is_some_and(|device| live.here.contains_key(&device));
            if here {
                live.wanted = Some((id.clone(), Instant::now()));
            }
            here
        };
        if !here {
            self.taken_back(&id);
        }
    }

    /// The app opened a project: one the other device edits is only shown.
    pub fn opened(&self) {
        let Some(host) = self.place.open() else { return };
        let id = carry::id_of(&host.session.path());
        let holder = {
            let live = self.live.lock().unwrap();
            match self.kind {
                Kind::Computer => live.holders.get(&id).map(|holder| holder.name.clone()),
                Kind::Phone => live.refused.as_ref().filter(|(refused, _)| *refused == id).map(|(_, by)| by.clone()),
            }
        };
        if let Some(name) = holder
            && let Err(error) = host.session.lend(Some(&name))
        {
            log::info!("The project stays open for editing: {error:#}");
        }
        self.nudge();
    }
}

pub(super) fn there(project: &Listed, device: &str, coming: bool) -> There {
    There {
        id: project.id.clone(),
        name: project.name.clone(),
        device: device.to_owned(),
        duration_us: project.duration_us,
        modified_ms: project.modified_ms.min(now_ms()),
        width: project.width,
        height: project.height,
        bytes: project.bytes,
        hash: project.hash.clone(),
        coming,
        newer: project.newer,
    }
}
