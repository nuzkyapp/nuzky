//! The phone's side: it finds the person's computers through the account, connects to those on the same network and
//! compares the projects once a second while Nuzky is in front. What needs no files goes over at once; files go over a
//! connection of their own, one project at a time, so an edit never waits behind a long video.

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use nuzky_account::{Device, Kind, Presence};

use super::carry::{self, Part};
use super::computer::there;
use super::plan::{self, Side, Step};
use super::wire::Wire;
use super::{Answer, Ask, Clash, Editing, LIMIT_GB, Listed, Mine, Nearby, Removed, Version, Whole, left, words};

const LOOK: Duration = Duration::from_secs(1);
/// The account is asked where the computer is again this often while none is connected.
const SEARCH: Duration = Duration::from_secs(20);
const SEARCH_CONNECTED: Duration = Duration::from_secs(10 * 60);
/// How long opening a project waits for the computer's last edits.
const OPENING: Duration = Duration::from_secs(4);
/// What failed is not tried again for this long.
const REST: Duration = Duration::from_secs(20);

pub(super) fn run(nearby: &Arc<Nearby>) {
    let mut visits: HashMap<String, std::thread::JoinHandle<()>> = HashMap::new();
    let mut asked: Option<Instant> = None;
    let mut announced = false;
    let mut news = 0;
    loop {
        crate::rest::wait();
        visits.retain(|_, visit| !visit.is_finished());
        let count = nearby.news();
        let every = if visits.is_empty() { SEARCH } else { SEARCH_CONNECTED };
        let signed_in = nearby.live.lock().unwrap().signed_in;
        if asked.is_none_or(|at| at.elapsed() >= every) || (count != news && !signed_in) {
            asked = Some(Instant::now());
            match announce(nearby, &mut announced) {
                Ok(_) => {}
                Err(error) => log::info!("The Nuzky account did not say where the computer is: {error:#}"),
            }
        }
        news = count;
        let computers: Vec<Device> = {
            let live = nearby.live.lock().unwrap();
            let near = live.devices.iter().filter(|d| d.kind == Kind::Computer && !d.addresses.is_empty());
            near.cloned().collect()
        };
        for computer in computers {
            if visits.contains_key(&computer.id) {
                continue;
            }
            let (id, nearby) = (computer.id.clone(), nearby.clone());
            let visit = std::thread::Builder::new().name("nearby-computer".into()).spawn(move || {
                if let Err(error) = Visit::start(&nearby, &computer).and_then(|mut visit| visit.go_on()) {
                    log::info!("{} is not here: {error:#}", computer.name);
                }
            });
            if let Ok(visit) = visit {
                visits.insert(id, visit);
            }
        }
        nearby.wait(news, Duration::from_secs(3));
    }
}

fn announce(nearby: &Nearby, announced: &mut bool) -> Result<()> {
    if nearby.leaving.load(Ordering::Acquire) {
        *announced = false;
        return Ok(());
    }
    if !*announced || !nearby.live.lock().unwrap().signed_in {
        let presence = Presence {
            name: crate::sync::computer().chars().take(80).collect(),
            kind: Kind::Phone,
            key: nearby.me.fingerprint.clone(),
            addresses: Vec::new(),
            port: 0,
        };
        if !nearby.place.account().announce(&presence)? {
            *announced = false;
            nearby.signed_out();
            return Ok(());
        }
        *announced = true;
    }
    nearby.meet().map(|_| ())
}

/// The connection, and whether the computer knows projects of teams.
fn connect(nearby: &Nearby, computer: &Device, bulk: bool) -> Result<(Wire, bool)> {
    let mut failed = anyhow::anyhow!("it has no address");
    for address in &computer.addresses {
        let Ok(ip) = address.parse::<IpAddr>() else { continue };
        match Wire::connect(SocketAddr::new(ip, computer.port), &nearby.me, &computer.key) {
            Ok(mut wire) => {
                let id = nearby.place.account().device_id().context("nobody is signed in")?;
                wire.send(&Ask::Hello { id, name: crate::sync::computer().to_owned(), bulk, teams: true })?;
                match wire.receive::<Answer>(&|| false)? {
                    Answer::Done => return Ok((wire, false)),
                    Answer::Hello { teams } => return Ok((wire, teams)),
                    _ => bail!("the computer did not greet back"),
                }
            }
            Err(error) => failed = error,
        }
    }
    Err(failed)
}

/// Files on their way, on a thread of their own.
struct Haul {
    id: String,
    over: Arc<AtomicBool>,
    failed: Arc<AtomicBool>,
}

struct Visit<'a> {
    nearby: &'a Arc<Nearby>,
    computer: &'a Device,
    wire: Wire,
    /// The computer knows projects of teams; an older one gets none.
    teams: bool,
    version: String,
    projects: Vec<Listed>,
    deleted: HashSet<String>,
    haul: Option<Haul>,
    /// Projects whose files have to go first, by their hashes, so they are not asked about every second.
    need_files: HashSet<(String, String)>,
    resting: HashMap<String, Instant>,
}

impl Drop for Visit<'_> {
    fn drop(&mut self) {
        self.nearby.live.lock().unwrap().there.remove(&self.computer.id);
        self.nearby.left(&self.computer.id);
    }
}

impl<'a> Visit<'a> {
    fn start(nearby: &'a Arc<Nearby>, computer: &'a Device) -> Result<Self> {
        let (wire, teams) = connect(nearby, computer, false)?;
        nearby.arrived(&computer.id);
        if let Some(editing) = &mut nearby.live.lock().unwrap().editing {
            editing.granted = None;
        }
        Ok(Self {
            nearby,
            computer,
            wire,
            teams,
            version: String::new(),
            projects: Vec::new(),
            deleted: HashSet::new(),
            haul: None,
            need_files: HashSet::new(),
            resting: HashMap::new(),
        })
    }

    fn ask(&mut self, ask: &Ask) -> Result<Answer> {
        self.wire.send(ask)?;
        self.wire.receive(&|| false)
    }

    fn go_on(&mut self) -> Result<()> {
        loop {
            crate::rest::wait();
            ensure!(self.nearby.live.lock().unwrap().signed_in, "nobody is signed in");
            let news = self.nearby.news();
            self.look()?;
            self.settle_editing()?;
            self.compare()?;
            self.nearby.wait(news, LOOK);
        }
    }

    fn look(&mut self) -> Result<()> {
        let open = self.nearby.live.lock().unwrap().editing.as_ref().map(|editing| editing.id.clone());
        let busy = self.nearby.place.open().is_some_and(|host| {
            open.as_deref() == Some(&carry::id_of(&host.session.path()))
                && host.session.state().is_ok_and(|state| state.open_run.is_some())
        });
        let wanted = match self.ask(&Ask::Look { seen: self.version.clone(), open, busy })? {
            Answer::Same { wanted } => wanted,
            Answer::There { version, projects, deleted, wanted } => {
                self.version = version;
                self.projects = projects;
                self.deleted = deleted.into_iter().collect();
                self.posters()?;
                wanted
            }
            _ => bail!("the computer answered something else"),
        };
        if let Some(id) = wanted.filter(|_| !busy) {
            self.give_back(&id)?;
        }
        Ok(())
    }

    /// Fetches the pictures of the projects that are only there.
    fn posters(&mut self) -> Result<()> {
        let have: HashSet<String> = self.nearby.mine().into_iter().map(|mine| mine.id).collect();
        for project in self.projects.clone().iter().filter(|project| !have.contains(&project.id)) {
            self.poster(project)?;
        }
        Ok(())
    }

    /// Fetches how the projects changed on both look there, for the question which version stays.
    fn clash_posters(&mut self, clashing: &HashSet<String>) -> Result<()> {
        for project in self.projects.clone().iter().filter(|project| clashing.contains(&project.id)) {
            self.poster(project)?;
        }
        Ok(())
    }

    fn poster(&mut self, project: &Listed) -> Result<()> {
        let known = self.nearby.live.lock().unwrap().posters.get(&project.id).is_some_and(|(h, _)| *h == project.hash);
        if known || project.newer {
            return Ok(());
        }
        if let Answer::Poster { png: Some(png) } = self.ask(&Ask::Poster { id: project.id.clone() })?
            && let Ok(png) = BASE64_STANDARD.decode(png)
        {
            let mut live = self.nearby.live.lock().unwrap();
            live.posters.insert(project.id.clone(), (project.hash.clone(), png));
        }
        Ok(())
    }

    /// The person wants the project back on the computer: it gets the last edits, then the phone only shows it.
    fn give_back(&mut self, id: &str) -> Result<()> {
        if let Some(host) = self.nearby.place.open().filter(|host| carry::id_of(&host.session.path()) == id) {
            host.session.lend(Some(&self.computer.name))?;
        }
        if let Some(mine) = self.nearby.mine().into_iter().find(|mine| mine.id == id) {
            let agreed = self.agreed(id);
            if agreed.as_ref().is_none_or(|agreed| agreed.mine != mine.carried.hash) {
                self.put(&mine, agreed.map(|agreed| agreed.theirs))?;
            }
        }
        {
            let mut live = self.nearby.live.lock().unwrap();
            live.editing.take_if(|editing| editing.id == id);
            live.refused = Some((id.to_owned(), self.computer.name.clone()));
        }
        self.ask(&Ask::Give { id: id.to_owned() })?;
        Ok(())
    }

    fn agreed(&self, id: &str) -> Option<plan::Agreed> {
        let state = self.nearby.state.lock().unwrap();
        state.peers.get(&self.computer.id)?.projects.get(id).cloned()
    }

    /// Asks the computer to leave the project of the phone's editor to the phone, and brings its last edits first.
    fn settle_editing(&mut self) -> Result<()> {
        let editing = self.nearby.live.lock().unwrap().editing.clone();
        let Some(Editing { id, asked, granted: None }) = editing else { return Ok(()) };
        let seen = if asked { None } else { self.agreed(&id).map(|agreed| agreed.theirs) };
        let Answer::Edit { granted, hash } = self.ask(&Ask::Edit { id: id.clone(), seen })? else {
            bail!("the computer answered something else")
        };
        if granted && let Some(hash) = hash {
            self.version.clear();
            self.look()?;
            let behind = self.agreed(&id).is_some_and(|agreed| agreed.theirs != hash);
            if behind {
                self.compare()?;
            }
        }
        let host = self.nearby.place.open().filter(|host| carry::id_of(&host.session.path()) == id);
        if let Some(host) = host {
            host.session.lend(if granted { None } else { Some(&self.computer.name) }).ok();
        }
        {
            let mut live = self.nearby.live.lock().unwrap();
            live.refused = (!granted).then(|| (id.clone(), self.computer.name.clone()));
            if let Some(editing) = live.editing.as_mut().filter(|editing| editing.id == id) {
                editing.granted = Some(granted);
                editing.asked = false;
            }
            if !granted {
                live.editing = None;
            }
        }
        self.nearby.nudge();
        Ok(())
    }

    fn compare(&mut self) -> Result<()> {
        let nearby = self.nearby;
        if let Some(haul) = self.haul.take_if(|haul| haul.over.load(Ordering::Acquire))
            && haul.failed.load(Ordering::Acquire)
        {
            self.resting.insert(haul.id, Instant::now());
        }
        if nearby.at_once.swap(false, Ordering::AcqRel) {
            self.resting.clear();
        }
        let mine = nearby.mine();
        let mut ids: Vec<(u64, String)> = mine.iter().map(|m| (m.modified_ms, m.id.clone())).collect();
        ids.extend(self.projects.iter().map(|p| (p.modified_ms, p.id.clone())));
        let known: Vec<String> = {
            let state = nearby.state.lock().unwrap();
            state.peers.get(&self.computer.id).map(|p| p.projects.keys().cloned().collect()).unwrap_or_default()
        };
        ids.extend(known.into_iter().map(|id| (0, id)));
        ids.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
        let mut done = HashSet::new();
        let mut clashing = HashSet::new();
        let mut waiting = Vec::new();
        for (_, id) in ids {
            if !done.insert(id.clone()) {
                continue;
            }
            let here = mine.iter().find(|m| m.id == id);
            let there = self.projects.iter().find(|p| p.id == id).cloned();
            let step = self.step(here, there.as_ref());
            if step == Step::Clash {
                clashing.insert(id.clone());
            }
            if here.is_none()
                && let Some(there) = &there
            {
                waiting.push((there.clone(), step == Step::Get && self.wants(there, &mine)));
            }
            if self.resting.get(&id).is_some_and(|since| since.elapsed() < REST) {
                continue;
            }
            match self.take_step(&id, step, here, there.as_ref(), &mine) {
                Ok(()) => {
                    self.resting.remove(&id);
                }
                Err(error) if format!("{error:#}").contains("GONE: ") => return Err(error),
                Err(error) => {
                    log::warn!("Copying a project with {} failed: {error:#}", self.computer.name);
                    nearby.say(Some(words(&error)));
                    self.resting.insert(id, Instant::now());
                }
            }
        }
        self.clash_posters(&clashing)?;
        self.show(&waiting, &clashing);
        if self.resting.is_empty() && nearby.live.lock().unwrap().here.len() == 1 {
            nearby.say(None);
        }
        Ok(())
    }

    fn step(&self, here: Option<&Mine>, there: Option<&Listed>) -> Step {
        let id = here.map(|m| &m.id).or(there.map(|p| &p.id));
        let mine = match here {
            Some(mine) if mine.busy || (mine.team && !self.teams) => Side::Busy,
            Some(mine) => Side::Has(&mine.carried.hash),
            None => Side::Absent,
        };
        let theirs = match there {
            Some(there) if there.busy || there.newer => Side::Busy,
            Some(there) => Side::Has(&there.hash),
            None if id.is_some_and(|id| self.deleted.contains(id)) => Side::Deleted,
            None => Side::Absent,
        };
        let (agreed, removed) = {
            let state = self.nearby.state.lock().unwrap();
            let agreed = state.peers.get(&self.computer.id).and_then(|peer| peer.projects.get(id?).cloned());
            // What was deleted on this computer and is there again was put back there.
            let gone = id.and_then(|id| state.gone.get(id)).filter(|gone| gone.by.as_ref() != Some(&self.computer.id));
            (agreed, gone.map(|gone| gone.how))
        };
        // A project that lies outside the computer's own folder is not made anew when its drive is away.
        if theirs == Side::Absent && agreed.is_some() && id.is_some_and(|id| id.starts_with("x-")) {
            return Step::Nothing;
        }
        plan::step(mine, theirs, agreed.as_ref(), removed)
    }

    /// Whether the phone takes this project by itself: the newest ones up to the limit, and those asked for.
    fn wants(&self, there: &Listed, mine: &[Mine]) -> bool {
        if self.nearby.live.lock().unwrap().asked_for.contains(&there.id) {
            return true;
        }
        let state = self.nearby.state.lock().unwrap();
        let limit = match state.limit_gb.unwrap_or(LIMIT_GB) {
            0 => return true,
            gigabytes => gigabytes << 30,
        };
        // What this phone took and nobody changed here since may make room for something newer.
        let stays = state.taken.iter().filter(|(id, _)| {
            mine.iter()
                .find(|m| m.id == **id)
                .is_none_or(|m| m.modified_ms >= there.modified_ms || !self.given(&state, m))
        });
        let newer = self.projects.iter().filter(|p| p.modified_ms > there.modified_ms && p.id != there.id);
        let newer = newer.filter(|p| !state.taken.contains_key(&p.id) && !mine.iter().any(|m| m.id == p.id));
        let newer = newer.filter(|p| !state.gone.contains_key(&p.id));
        let taken: u64 = stays.map(|(_, bytes)| bytes).sum::<u64>() + newer.map(|p| p.bytes).sum::<u64>();
        taken.saturating_add(there.bytes) <= limit
    }

    /// Whether the computer has the project as it is here.
    fn given(&self, state: &super::State, mine: &Mine) -> bool {
        let agreed = state.peers.get(&self.computer.id).and_then(|peer| peer.projects.get(&mine.id));
        let there = self.projects.iter().find(|p| p.id == mine.id);
        agreed.zip(there).is_some_and(|(a, there)| a.mine == mine.carried.hash && a.theirs == there.hash)
    }

    /// Takes the oldest projects the computer has as well off the phone, until `there` fits the limit.
    fn make_room(&self, there: &Listed, mine: &[Mine]) -> Result<()> {
        let open = self.nearby.place.open().map(|host| carry::id_of(&host.session.path()));
        let mut oldest: Vec<&Mine> = Vec::new();
        {
            let state = self.nearby.state.lock().unwrap();
            let limit = match state.limit_gb.unwrap_or(LIMIT_GB) {
                0 => return Ok(()),
                gigabytes => gigabytes << 30,
            };
            let mut taken: u64 = state.taken.values().sum::<u64>() + there.bytes;
            for project in mine.iter().rev() {
                let bytes = state.taken.get(&project.id).copied().unwrap_or_default();
                let older = project.modified_ms < there.modified_ms && open.as_ref() != Some(&project.id);
                if taken > limit && bytes > 0 && older && self.given(&state, project) {
                    taken -= bytes;
                    oldest.push(project);
                }
            }
        }
        for project in oldest {
            log::info!("{} goes from the phone to make room; the computer has it", project.name);
            self.nearby.place.remove(&project.path)?;
            self.nearby.change(|state| {
                state.taken.remove(&project.id);
                if let Some(peer) = state.peers.get_mut(&self.computer.id) {
                    peer.projects.remove(&project.id);
                }
            });
            self.nearby.place.projects_changed();
        }
        Ok(())
    }

    fn take_step(
        &mut self,
        id: &str,
        step: Step,
        here: Option<&Mine>,
        there: Option<&Listed>,
        mine: &[Mine],
    ) -> Result<()> {
        let nearby = self.nearby;
        match (step, here, there) {
            (Step::Agree, Some(here), Some(there)) => {
                nearby.agree(&self.computer.id, id, &here.carried.hash, &there.hash);
            }
            (Step::Get, here, Some(there)) => {
                if here.is_some() || self.wants(there, mine) {
                    self.get(there, here.map(|here| here.carried.hash.as_str()), mine)?;
                }
            }
            (Step::Put, Some(here), there) => self.put(here, there.map(|there| there.hash.clone()))?,
            (Step::Clash, Some(here), Some(there)) => {
                let chosen = nearby.live.lock().unwrap().chosen.get(id).cloned();
                let between = |mine: &str, theirs: &str| mine == here.carried.hash && theirs == there.hash;
                match chosen.filter(|(_, ours, theirs)| between(ours, theirs) && self.answered(id)) {
                    Some((true, ..)) => self.put(here, Some(there.hash.clone()))?,
                    Some((false, ..)) => self.get(there, Some(&here.carried.hash), mine)?,
                    None => {}
                }
            }
            (Step::TrashHere, Some(here), _) => {
                let open = nearby.place.open().is_some_and(|host| carry::id_of(&host.session.path()) == id);
                if !open {
                    nearby.trash_for(&self.computer.id, id, &here.path)?;
                    self.forget(id);
                }
            }
            (Step::TrashThere, _, Some(there)) => {
                match self.ask(&Ask::Trash { id: id.to_owned(), base: there.hash.clone() })? {
                    Answer::Done => self.forget(id),
                    // It is open there, and goes once it closes.
                    Answer::No { why } if why.contains("OPEN_HERE") => {}
                    Answer::No { why } => bail!(why),
                    _ => {}
                }
            }
            (Step::Forget, ..) => self.forget(id),
            _ => {}
        }
        Ok(())
    }

    /// Whether the person answered which version stays.
    fn answered(&self, id: &str) -> bool {
        !self.nearby.live.lock().unwrap().clashes.iter().any(|clash| clash.id == id)
    }

    fn forget(&self, id: &str) {
        self.nearby.change(|state| {
            state.taken.remove(id);
            if let Some(peer) = state.peers.get_mut(&self.computer.id) {
                peer.projects.remove(id);
            }
        });
    }

    /// Takes the computer's version, once its files are here.
    fn get(&mut self, there: &Listed, base: Option<&str>, mine: &[Mine]) -> Result<()> {
        let nearby = self.nearby;
        let waits = (there.id.clone(), there.hash.clone());
        if self.haul.is_some() && self.need_files.contains(&waits) {
            return Ok(());
        }
        let Answer::Project { project, body, parts } = self.ask(&Ask::Read { id: there.id.clone() })? else {
            return Ok(());
        };
        let missing = nearby.missing(&parts);
        if !missing.is_empty() {
            self.need_files.insert(waits);
            if self.haul.is_some() || nearby.live.lock().unwrap().paused {
                return Ok(());
            }
            let bytes = missing.iter().map(|(part, here)| part.bytes.saturating_sub(*here)).sum();
            if base.is_none() {
                self.make_room(there, mine)?;
            }
            ensure!(nearby.room_for(bytes), "FULL_HERE: no room for {bytes} bytes");
            self.haul(&project, &parts, missing, Vec::new());
            return Ok(());
        }
        self.need_files.remove(&waits);
        let bytes = project.bytes;
        let device = &self.computer.name;
        if let Some(hash) = nearby.receive(&project.id, body, &parts, base, project.modified_ms, device)? {
            nearby.agree(&self.computer.id, &project.id, &hash, &project.hash);
            let mut live = nearby.live.lock().unwrap();
            live.asked_for.remove(&project.id);
            live.chosen.remove(&project.id);
            drop(live);
            if base.is_none() {
                nearby.change(|state| state.taken.insert(project.id.clone(), bytes));
            }
        }
        Ok(())
    }

    /// Gives the computer this phone's version, once its files are there. `base` is what it replaces there.
    fn put(&mut self, here: &Mine, base: Option<String>) -> Result<()> {
        if here.team && !self.teams {
            return Ok(());
        }
        let nearby = self.nearby;
        let waits = (here.id.clone(), here.carried.hash.clone());
        if self.haul.is_some() && self.need_files.contains(&waits) {
            return Ok(());
        }
        let parts = here.carried.at_hand();
        let poster = if base.is_none() {
            let picture = nearby.place.library().poster_picture(&here.path).ok().flatten();
            picture.map(|picture| BASE64_STANDARD.encode(picture.png))
        } else {
            None
        };
        let offer = Ask::Offer { project: Nearby::listed(here), parts: parts.clone(), poster };
        let files = match self.ask(&offer)? {
            Answer::Need { files } => files,
            Answer::No { why } if why.contains("PAUSED") => return Ok(()),
            Answer::No { why } => bail!(why),
            _ => bail!("the computer answered something else"),
        };
        if !files.is_empty() {
            self.need_files.insert(waits);
            if self.haul.is_some() || nearby.live.lock().unwrap().paused {
                return Ok(());
            }
            let sources = files
                .into_iter()
                .filter_map(|(key, there)| {
                    let part = parts.iter().find(|part| part.key == key)?.clone();
                    Some((part, there))
                })
                .collect::<Vec<_>>();
            self.haul(&Nearby::listed(here), &parts, Vec::new(), sources);
            return Ok(());
        }
        self.need_files.remove(&waits);
        let ask =
            Ask::Write { id: here.id.clone(), body: here.carried.body.clone(), base, modified_ms: here.modified_ms };
        match self.ask(&ask)? {
            Answer::Written { hash } => {
                nearby.agree(&self.computer.id, &here.id, &here.carried.hash, &hash);
                nearby.change(|state| state.gone.remove(&here.id));
                nearby.live.lock().unwrap().chosen.remove(&here.id);
            }
            // The next look sees what it is there now.
            Answer::Changed => self.version.clear(),
            Answer::No { why } => bail!(why),
            _ => bail!("the computer answered something else"),
        }
        Ok(())
    }

    /// Copies files on a connection of its own: `get` from the computer, `put` to it.
    fn haul(&mut self, project: &Listed, parts: &[Part], get: Vec<(Part, u64)>, put: Vec<(Part, u64)>) {
        let (over, failed) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        self.haul = Some(Haul { id: project.id.clone(), over: over.clone(), failed: failed.clone() });
        let (nearby, computer) = (self.nearby.clone(), self.computer.clone());
        let (id, name) = (project.id.clone(), project.name.clone());
        let total: u64 = parts.iter().map(|part| part.bytes).sum();
        let sending = !put.is_empty();
        let left: u64 = get.iter().chain(&put).map(|(part, there)| part.bytes.saturating_sub(*there)).sum();
        let whole = Whole { id, name, done: total.saturating_sub(left), total };
        let spawned = std::thread::Builder::new().name("nearby-files".into()).spawn(move || {
            nearby.show_copying(whole.copying(&computer.name, sending));
            let files = if sending { put } else { get };
            if let Err(error) = carry_files(&nearby, &computer, whole, files, sending) {
                log::info!("Copying files with {} stopped: {error:#}", computer.name);
                failed.store(true, Ordering::Release);
            }
            nearby.live.lock().unwrap().copying = None;
            over.store(true, Ordering::Release);
            nearby.tell();
            nearby.nudge();
        });
        if let Err(error) = spawned {
            log::warn!("Cannot copy files: {error}");
            self.haul = None;
        }
    }

    /// Shows what is only there and what both changed.
    fn show(&self, waiting: &[(Listed, bool)], clashing: &HashSet<String>) {
        let nearby = self.nearby;
        let mine = nearby.mine();
        let hauling = self.haul.as_ref().map(|haul| haul.id.as_str());
        let there = waiting
            .iter()
            .filter(|(project, _)| !mine.iter().any(|m| m.id == project.id))
            .map(|(project, coming)| {
                there(project, &self.computer.name, *coming || hauling == Some(project.id.as_str()))
            })
            .collect::<Vec<_>>();
        let mut live = nearby.live.lock().unwrap();
        let mut clashes: Vec<Clash> = live.clashes.iter().filter(|c| c.device != self.computer.name).cloned().collect();
        for id in clashing {
            let (Some(here), Some(project)) =
                (mine.iter().find(|m| m.id == *id), self.projects.iter().find(|p| p.id == *id))
            else {
                continue;
            };
            let hashes = (here.carried.hash.clone(), project.hash.clone());
            let known = live.chosen.get(id).is_some_and(|(_, m, t)| (m, t) == (&hashes.0, &hashes.1));
            let shown = live.clashes.iter().any(|clash| clash.id == *id);
            if known && !shown {
                continue;
            }
            live.chosen.insert(id.clone(), (true, hashes.0, hashes.1));
            clashes.push(Clash {
                id: id.clone(),
                path: crate::library::key(&here.path),
                name: here.name.clone(),
                device: self.computer.name.clone(),
                mine: Version { modified_ms: here.modified_ms, duration_us: here.duration_us },
                theirs: Version { modified_ms: project.modified_ms, duration_us: project.duration_us },
            });
        }
        let changed =
            live.clashes != clashes || live.there.get(&self.computer.id).map_or(!there.is_empty(), |now| *now != there);
        live.clashes = clashes;
        live.there.insert(self.computer.id.clone(), there);
        drop(live);
        if changed {
            nearby.tell();
        }
    }
}

fn carry_files(
    nearby: &Nearby,
    computer: &Device,
    mut whole: Whole,
    files: Vec<(Part, u64)>,
    sending: bool,
) -> Result<()> {
    let (mut wire, _) = connect(nearby, computer, true)?;
    let stopped = || nearby.stop_copying.load(Ordering::Relaxed) || !nearby.live.lock().unwrap().signed_in;
    let started = Instant::now();
    let mut went = 0;
    for (part, from) in files {
        ensure!(!stopped(), "GONE: stopped");
        let before = whole.done;
        let mut moved = 0;
        let mut progress = |bytes: u64| {
            moved += bytes;
            went += bytes;
            let done = before + moved;
            nearby.progress(done, left(started, went, whole.total.saturating_sub(done)));
        };
        if sending {
            let source = {
                let live = nearby.live.lock().unwrap();
                live.carried
                    .values()
                    .find_map(|(_, carried, _)| carried.sources.get(&part.key).filter(|path| path.is_file()).cloned())
            };
            let source = source.context("MEDIA_NOT_HERE: a file of the project is gone")?;
            wire.send(&Ask::Take { part: part.clone(), from, whole: whole.clone() })?;
            Nearby::send_file(&mut wire, &source, from, part.bytes - from, &stopped, &mut progress)?;
            match wire.receive(&stopped)? {
                Answer::Done => {}
                _ => bail!("the computer did not take the file"),
            }
        } else {
            wire.send(&Ask::File { key: part.key.clone(), from, whole: whole.clone() })?;
            match wire.receive(&stopped)? {
                Answer::Bytes { count } if count == part.bytes - from => {}
                Answer::No { why } => bail!("GONE: the computer kept the file: {why}"),
                _ => bail!("the file changed on the computer"),
            }
            nearby.store_file(&mut wire, &part, from, &stopped, &mut progress)?;
        }
        whole.done = before + moved;
    }
    Ok(())
}

impl Nearby {
    /// The phone's editor opens the project: the computer leaves it to the phone, whose copy gets its last edits
    /// first. Answers when that is done, or without the computer after a moment.
    pub fn opening(&self, path: &std::path::Path) {
        let id = carry::id_of(path);
        {
            let mut live = self.live.lock().unwrap();
            live.refused = None;
            live.editing = Some(Editing { id: id.clone(), asked: true, granted: None });
            if live.here.is_empty() {
                return;
            }
        }
        self.nudge();
        let until = Instant::now() + OPENING;
        while Instant::now() < until {
            let news = self.news();
            let answered = {
                let live = self.live.lock().unwrap();
                live.here.is_empty() || live.editing.as_ref().is_none_or(|e| e.id != id || e.granted.is_some())
            };
            if answered {
                return;
            }
            self.wait(news, Duration::from_millis(200));
        }
    }

    /// The phone's editor closed, so the computer may edit the project again.
    pub fn closed(&self) {
        let mut live = self.live.lock().unwrap();
        live.editing = None;
        live.refused = None;
        drop(live);
        self.nudge();
    }

    /// The app came back to the front with this project in its editor.
    pub fn back(&self) {
        if let Some(editing) = &mut self.live.lock().unwrap().editing {
            editing.asked = false;
        }
        self.nudge();
    }

    pub(super) fn phone_edits(&self, id: &str) {
        self.live.lock().unwrap().editing = Some(Editing { id: id.to_owned(), asked: true, granted: None });
        let here = !self.live.lock().unwrap().here.is_empty();
        if !here && let Some(host) = self.place.open() {
            host.session.lend(None).ok();
            self.live.lock().unwrap().refused = None;
        }
        self.nudge();
    }

    /// Whether the person took the project off this phone alone, or deleted it everywhere.
    pub fn how_removed(&self, id: &str) -> Option<Removed> {
        self.state.lock().unwrap().gone.get(id).map(|gone| gone.how)
    }
}
