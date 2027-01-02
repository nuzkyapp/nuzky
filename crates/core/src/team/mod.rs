//! Several agents of the AI panel on one message. The first works in the open project, as the panel's agent always
//! does, and makes what all of them share. The others go on from its conversation at the same time, each on a copy of
//! the project in Nuzky's own data. Then either their work comes together in the project, which the first agent looks
//! over, or each copy is a version the user picks from. The open project takes changes only through its own runs, so
//! it is one undo step whatever the agents did, and it stays locked while they work.

pub mod copies;
pub mod merge;
pub mod plan;

use copies::Copies;
use merge::{Part, merge};
pub use plan::{Ask, Mode, Plan};

use crate::agent_panel::AgentPanel;
use nuzky_agent::{AgentEvent, ErrorCode, Message, Turn};
use nuzky_engine::Project;
use nuzky_mcp::known::Known;
use nuzky_session::host::Host;
use nuzky_session::turns::{Queue, Turns};
use nuzky_session::{EndAction, Mode as Open, ProjectSession, SessionEvent, Target};
use serde::Serialize;
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak, mpsc};
use std::time::{Duration, Instant};

/// A copy's run ends with its agent; it only has to outlast a wait for the other agents' work.
const COPY_IDLE: Duration = Duration::from_secs(3600);
/// How often the open project's run hears that the agents still work, well inside its idle timeout.
const TOUCH: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Working,
    /// Its work waits while the device does another agent's.
    Waiting,
    Done,
    Stopped,
    Limit,
    Failed,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberInfo {
    pub name: String,
    pub task: String,
}

/// A version an agent made, kept among the project's versions.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Look {
    pub member: usize,
    pub name: String,
    /// What sets it apart, in a few words.
    pub about: String,
    /// Its place among the project's versions (`list_history`).
    pub version: u64,
    /// The conversation of the agent that made it, for the chat to go on with once the user picks it.
    pub session: String,
    /// The agent finished it; false when it was stopped or failed half way.
    pub finished: bool,
}

/// What the panel hears about a team, besides the events of a single agent's turn.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum TeamEvent {
    Team {
        mode: Mode,
        members: Vec<MemberInfo>,
    },
    Member {
        member: usize,
        event: AgentEvent,
    },
    #[serde(rename_all = "camelCase")]
    MemberState {
        member: usize,
        state: State,
        message: Option<String>,
    },
    /// The agent changed its copy, so what shows it is out of date.
    MemberChanged {
        member: usize,
    },
    Looks {
        looks: Vec<Look>,
    },
    /// The agents' work is together in the project.
    Together,
}

/// Puts the kept version `version` in place of the open project. It joins the undo step of what the first agent did for
/// the message the version was made for while nothing came between, so one undo takes back all that message did.
pub fn use_look(host: &Arc<Host>, panel: &AgentPanel, version: u64) -> anyhow::Result<()> {
    let target = Target::Index(version);
    let project = host.session.kept(&target)?;
    let label = host.session.list_history(usize::MAX)?.versions.into_iter().find(|v| v.index == version);
    let label = label.map_or_else(|| format!("Version {version}"), |version| version.label);
    let run = host.session.begin_version_run(label, &panel.job_owner(host), version)?.run_id;
    let replaced = host.session.replace_in_run(&run, project);
    host.session.end_run(&run, if replaced.is_ok() { EndAction::Keep } else { EndAction::Discard })?;
    replaced.map(drop)
}

/// How a kept version looks (`still`).
pub fn look_still(host: &Host, version: u64, at_us: Option<i64>) -> anyhow::Result<String> {
    still(&host.session.kept(&Target::Index(version))?, &host.session.state()?.project, &host.cache_dir, at_us)
}

/// A frame of `project` at `at_us` as a JPEG data URL, about 320 pixels on the long side. Without a time it is the middle
/// of its first motion graphic or title, which tells looks apart better than the footage does: one that `shared`, which
/// the looks were made from, does not have, when there is one.
pub fn still(project: &Project, shared: &Project, cache: &Path, at_us: Option<i64>) -> anyhow::Result<String> {
    use base64::Engine as _;
    use nuzky_engine::model::ClipContent;
    let old: HashSet<&str> = shared.tracks.iter().flat_map(|t| &t.clips).map(|clip| clip.id.as_str()).collect();
    let clips = |own: bool, wanted: fn(&ClipContent) -> bool| {
        let clips = project.tracks.iter().filter(|t| !t.hidden && !t.is_captions()).flat_map(|t| &t.clips);
        let clips = clips.filter(|clip| !own || !old.contains(clip.id.as_str()));
        clips.filter(|clip| wanted(&clip.content)).min_by_key(|clip| clip.start_us)
    };
    let telling = [true, false]
        .into_iter()
        .find_map(|own| {
            clips(own, |content| matches!(content, ClipContent::Graphic { .. }))
                .or_else(|| clips(own, |content| matches!(content, ClipContent::Text { .. })))
        })
        .map_or(project.duration_us() / 3, |clip| clip.start_us + clip.duration_us / 2);
    let at = at_us.unwrap_or(telling).clamp(0, (project.duration_us() - 1).max(0));
    let (w, h) = (project.canvas.width.max(1) as f32, project.canvas.height.max(1) as f32);
    let k = 320.0 / w.max(h);
    let side = |v: f32| ((v * k).round() as u32).max(16) & !1;
    let mut renderer = nuzky_engine::Renderer::new()?;
    renderer.use_mattes(cache.to_owned(), nuzky_engine::Pending::Original);
    let rgba = renderer.render(project, at, side(w), side(h), nuzky_engine::Wait::Exact, false)?;
    let jpeg = nuzky_engine::thumbnail::jpeg(&rgba, side(w), side(h), 3)?;
    Ok(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(jpeg)))
}

/// What an agent on a copy starts with.
pub struct Start {
    /// The copy, open in the app, and its file.
    pub host: Arc<Host>,
    pub project: PathBuf,
    /// Owns the jobs it starts.
    pub owner: String,
    /// The agent's own conversation, which goes on from the first agent's, `fork_of`, and leaves that one as it is.
    pub session: String,
    pub fork_of: String,
    pub prompt: Message,
}

/// An agent at work on its copy, with what only it needs meanwhile, such as the socket its tools reach the copy by.
pub struct Started {
    pub turn: Turn,
    pub with: Option<Box<dyn Send>>,
}

/// What the app does for a team. How an agent runs is its matter alone: as a program with Nuzky's bridge, or in the app
/// with a copy of the first agent's conversation. The panel keeps a team after its message, so a shell holds the open
/// project's `Host` only weakly: it could not be opened again otherwise.
pub trait Shell: Send + Sync {
    /// How many agents work at once; the others start as those end.
    fn at_once(&self) -> usize {
        plan::MOST_AGENTS
    }
    fn start(&self, start: Start, emit: Box<dyn FnMut(AgentEvent) + Send>) -> Result<Started, String>;
    /// Has the first agent go on in its own conversation, in the open project, as part of the same message.
    fn go_on(&self, prompt: Message) -> Result<(), String>;
    fn emit(&self, event: TeamEvent);
    /// Ends the message: its last event.
    fn end(&self, event: AgentEvent);
}

struct Member {
    share: plan::Share,
    session: String,
    host: Arc<Host>,
    started: Option<Started>,
    /// Its last words, for the first agent.
    said: String,
    ended: Option<State>,
}

struct Work {
    host: Arc<Host>,
    /// The open project's run that keeps it locked.
    run: String,
    /// The project with all its timelines, as the copies were made.
    whole: Project,
    base: Project,
    members: Vec<Member>,
    looks: Vec<Look>,
    copies: Copies,
    /// What the user wrote while the agents worked, for those that start later and for the first one after them all.
    told: Vec<Message>,
    /// Why what an agent made could not be kept, so the user hears of it.
    lost: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// The first agent works, or goes on after the others: the panel's own turn.
    First,
    Copies,
    Over,
}

pub struct Team {
    pub ask: Ask,
    shell: Box<dyn Shell>,
    phase: Mutex<Phase>,
    work: Mutex<Option<Work>>,
    /// Held while the work ends, so a stop that comes meanwhile returns once the project is unlocked.
    ending: Mutex<()>,
    stopped: AtomicBool,
    reader: Mutex<plan::Reader>,
    /// The first agent asked the user something, which comes before any other agent starts.
    asked: AtomicBool,
    together: AtomicBool,
    /// Lets go of the copies after the agents ended.
    leaving: Mutex<Option<std::thread::JoinHandle<()>>>,
}

/// The state of the project at `path` for an agent about to start on it.
fn as_it_is(host: &Arc<Host>, path: &Path, owner: &str) -> String {
    Known::new(host, path, owner).map_or_else(|_| "[Nuzky] Call get_state first.".to_owned(), |known| known.as_it_is())
}

fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

impl Team {
    pub fn new(ask: Ask, shell: Box<dyn Shell>) -> Result<Arc<Self>, String> {
        if !(2..=plan::MOST_AGENTS).contains(&ask.agents) {
            return Err(format!("Choose 2 to {} agents.", plan::MOST_AGENTS));
        }
        Ok(Arc::new(Self {
            ask,
            shell,
            phase: Mutex::new(Phase::First),
            work: Mutex::default(),
            ending: Mutex::default(),
            stopped: AtomicBool::new(false),
            reader: Mutex::default(),
            asked: AtomicBool::new(false),
            together: AtomicBool::new(false),
            leaving: Mutex::default(),
        }))
    }

    pub fn running(&self) -> bool {
        *self.phase.lock().unwrap() != Phase::Over
    }

    /// Whether agents work on copies now, rather than the first one in the open project.
    pub fn on_copies(&self) -> bool {
        *self.phase.lock().unwrap() == Phase::Copies
    }

    pub fn over(&self) {
        *self.phase.lock().unwrap() = Phase::Over;
    }

    /// The first agent's event as the panel shows it; None when it is not for the panel, or when the message goes on
    /// with the other agents: then `copies` starts them.
    pub fn see(self: &Arc<Self>, event: AgentEvent, copies: impl FnOnce(Option<String>)) -> Vec<AgentEvent> {
        match event {
            AgentEvent::Text { text } => {
                let shown = self.reader.lock().unwrap().read(&text);
                if shown.is_empty() { Vec::new() } else { vec![AgentEvent::Text { text: shown }] }
            }
            AgentEvent::Tool { ref name, .. } => {
                if name.ends_with("suggest_options") {
                    self.asked.store(true, Ordering::Release);
                }
                vec![event]
            }
            AgentEvent::Session { .. } | AgentEvent::Step => vec![event],
            AgentEvent::Done { stopped: false } if !self.together.load(Ordering::Acquire) => {
                let (held, plan) = self.reader.lock().unwrap().finish();
                let mut shown: Vec<_> =
                    (!held.is_empty()).then_some(AgentEvent::Text { text: held }).into_iter().collect();
                let mut phase = self.phase.lock().unwrap();
                let stopped = self.stopped.load(Ordering::Acquire);
                if (self.asked.load(Ordering::Acquire) && plan.is_none()) || stopped {
                    *phase = Phase::Over;
                    shown.push(AgentEvent::Done { stopped });
                } else {
                    // From here Stop is the team's, also before the first of the others starts.
                    *phase = Phase::Copies;
                    drop(phase);
                    copies(plan);
                }
                shown
            }
            AgentEvent::Done { .. } | AgentEvent::Error { .. } => {
                self.over();
                vec![event]
            }
        }
    }

    /// Sends the other agents off on copies of the project as the first one left it, `first` its conversation, and
    /// waits for them. Runs on a thread of its own.
    pub fn work(self: Arc<Self>, host: Arc<Host>, owner: String, first: String, written: Option<String>) {
        if let Err(error) = self.clone().try_work(host, &owner, &first, written.as_deref()) {
            log::warn!(target: "agent", "The agents' copies: {error:#}");
            self.finish();
            self.over();
            self.shell.end(AgentEvent::Error { code: ErrorCode::AgentFailed, message: format!("{error:#}") });
        }
    }

    fn try_work(
        self: Arc<Self>,
        host: Arc<Host>,
        owner: &str,
        first: &str,
        written: Option<&str>,
    ) -> anyhow::Result<()> {
        if self.stopped.load(Ordering::Acquire) {
            return self.ended_stopped();
        }
        let label = match self.ask.mode {
            Mode::Split => format!("{} agents share the work", self.ask.agents),
            Mode::Looks => format!("Making {} versions", self.ask.agents),
        };
        let run = host.session.begin_panel_run(label, None, owner)?.run_id;
        // The copies are of the open timeline alone; what comes of them goes back in its place (`Project::with_open`).
        let whole = host.session.state()?.project;
        let base = whole.only(whole.open_timeline().0)?;
        let plan = plan::plan(written, self.ask, &base);
        let queue = Queue::for_this_computer();
        let work = Copies::new().and_then(|copies| {
            let members = plan
                .shares
                .iter()
                .enumerate()
                .map(|(i, share)| self.member(i, share, &base, &copies.path, &host, &queue))
                .collect::<anyhow::Result<Vec<_>>>()?;
            Ok(Work {
                host: host.clone(),
                run: run.clone(),
                whole: whole.clone(),
                base: base.clone(),
                members,
                looks: Vec::new(),
                copies,
                told: Vec::new(),
                lost: None,
            })
        });
        let work = match work {
            Ok(work) => work,
            Err(error) => {
                host.session.end_run(&run, EndAction::Discard).ok();
                return Err(error);
            }
        };
        let starts: Vec<_> = work
            .members
            .iter()
            .enumerate()
            .map(|(i, member)| {
                let owner = new_id();
                member.host.jobs.begin_conversation(&owner);
                Start {
                    host: member.host.clone(),
                    project: member.host.session.path(),
                    owner,
                    session: member.session.clone(),
                    fork_of: first.to_owned(),
                    prompt: Message::from(plan::share_prompt(self.ask, &plan, i).as_str()),
                }
            })
            .collect();
        *self.work.lock().unwrap() = Some(work);
        self.shell.emit(TeamEvent::Team {
            mode: self.ask.mode,
            members: plan
                .shares
                .iter()
                .map(|share| MemberInfo { name: share.name.clone(), task: share.task.clone() })
                .collect(),
        });
        let (tell, ends) = mpsc::channel();
        let mut left = starts.len();
        let mut waiting: VecDeque<_> = starts.into_iter().enumerate().collect();
        let mut failed = None;
        let mut touched = Instant::now();
        while left > 0 && !self.stopped.load(Ordering::Acquire) {
            while left - waiting.len() < self.shell.at_once().max(1)
                && !self.stopped.load(Ordering::Acquire)
                && let Some((i, start)) = waiting.pop_front()
            {
                self.start(i, start, &tell);
            }
            if touched.elapsed() >= TOUCH {
                touched = Instant::now();
                host.session.touch_run(None, |id| id == run).ok();
            }
            // Stop and edit revokes the run without asking the team.
            if host.session.check_run(&run).is_err() {
                self.stopped.store(true, Ordering::Release);
                break;
            }
            let Ok((i, event)) = ends.recv_timeout(Duration::from_millis(250)) else { continue };
            left -= 1;
            if let AgentEvent::Error { .. } = &event {
                failed = Some(event.clone());
            }
            self.member_ended(i, &event);
        }
        let done = self.finish();
        let Some(done) = done.filter(|_| !self.stopped.load(Ordering::Acquire)) else {
            return self.ended_stopped();
        };
        let lost = done.lost.is_some();
        if let Some(message) = done.lost {
            failed = Some(AgentEvent::Error { code: ErrorCode::AgentFailed, message });
        }
        if done.made == 0 {
            self.over();
            self.shell.end(failed.unwrap_or(AgentEvent::Done { stopped: false }));
            return Ok(());
        }
        match self.ask.mode {
            Mode::Looks => {
                self.over();
                // An agent's own end shows in its tab; only a version that was lost ends the message with an error.
                self.shell.end(failed.filter(|_| lost).unwrap_or(AgentEvent::Done { stopped: false }));
            }
            Mode::Split => {
                {
                    // A Stop until now is seen here; a later one finds the message in the first agent's hands.
                    let mut phase = self.phase.lock().unwrap();
                    if self.stopped.load(Ordering::Acquire) {
                        drop(phase);
                        return self.ended_stopped();
                    }
                    self.together.store(true, Ordering::Release);
                    *phase = Phase::First;
                }
                let state = as_it_is(&host, &host.session.path(), owner);
                let prompt = plan::last_prompt(&done.said, &done.left_out, &state, &done.told);
                if let Err(message) = self.shell.go_on(prompt) {
                    self.over();
                    self.shell.end(AgentEvent::Error { code: ErrorCode::AgentFailed, message });
                }
            }
        }
        Ok(())
    }

    fn ended_stopped(&self) -> anyhow::Result<()> {
        self.over();
        self.shell.end(AgentEvent::Done { stopped: true });
        Ok(())
    }

    fn start(self: &Arc<Self>, i: usize, mut start: Start, tell: &mpsc::Sender<(usize, AgentEvent)>) {
        start.prompt.text.push_str(&format!("\n\n{}", as_it_is(&start.host, &start.project, &start.owner)));
        let heard = match self.work.lock().unwrap().as_ref() {
            Some(work) if work.members[i].ended.is_none() => {
                plan::add_told(&mut start.prompt, &work.told);
                work.told.len()
            }
            // Stopped before it began.
            _ => {
                tell.send((i, AgentEvent::Done { stopped: true })).ok();
                return;
            }
        };
        self.shell.emit(TeamEvent::MemberState { member: i, state: State::Working, message: None });
        let (team, ended) = (Arc::downgrade(self), tell.clone());
        let emit = Box::new(move |event: AgentEvent| {
            if let Some(team) = team.upgrade() {
                team.member_event(i, &event);
            }
            if let AgentEvent::Done { .. } | AgentEvent::Error { .. } = event {
                ended.send((i, event)).ok();
            }
        });
        match self.shell.start(start, emit) {
            Ok(started) => match self.work.lock().unwrap().as_mut() {
                Some(work) if work.members[i].ended.is_none() => {
                    // Sent while it started.
                    for message in &work.told[heard..] {
                        started.turn.steer(message);
                    }
                    work.members[i].started = Some(started);
                }
                _ => started.turn.stop(),
            },
            Err(message) => {
                tell.send((i, AgentEvent::Error { code: ErrorCode::AgentFailed, message })).ok();
            }
        }
    }

    fn member(
        self: &Arc<Self>,
        i: usize,
        share: &plan::Share,
        base: &Project,
        folder: &Path,
        host: &Arc<Host>,
        queue: &Arc<Queue>,
    ) -> anyhow::Result<Member> {
        let path = folder.join(format!("{}.nuzky", i + 1));
        nuzky_session::store::create(&path, base)?;
        nuzky_mcp::cut_level::carry(&host.session.path(), &path)?;
        let (events, changes) = mpsc::channel();
        let session = ProjectSession::open_with_idle_timeout(&path, Open::Write, COPY_IDLE, Some(events))?;
        self.tell_changes(i, changes)?;
        let team = Arc::downgrade(self);
        let turns = Turns::new(queue.clone(), move |waits| {
            if let Some(team) = team.upgrade() {
                let state = if waits { State::Waiting } else { State::Working };
                team.shell.emit(TeamEvent::MemberState { member: i, state, message: None });
            }
        });
        let copy = Arc::new(Host::copy(session, host.cache_dir.clone(), turns)?);
        Ok(Member {
            share: share.clone(),
            session: new_id(),
            host: copy,
            started: None,
            said: String::new(),
            ended: None,
        })
    }

    /// Says that agent `i` changed its copy, until the copy closes.
    fn tell_changes(self: &Arc<Self>, i: usize, changes: mpsc::Receiver<SessionEvent>) -> std::io::Result<()> {
        let team = Arc::downgrade(self);
        let tell = move || {
            while let Ok(event) = changes.recv() {
                let more =
                    changes.try_iter().fold(false, |more, event| more | matches!(event, SessionEvent::Changed { .. }));
                if more || matches!(event, SessionEvent::Changed { .. }) {
                    let Some(team) = team.upgrade() else { return };
                    team.shell.emit(TeamEvent::MemberChanged { member: i });
                }
            }
        };
        std::thread::Builder::new().name("nuzky-copy-changes".into()).spawn(tell).map(drop)
    }

    /// The project as agent `i` has made it so far, with the timelines it does not see; None once no copies are left.
    pub fn project(&self, i: usize) -> Option<Project> {
        let work = self.work.lock().unwrap();
        let work = work.as_ref()?;
        let copy = work.members.get(i)?.host.session.state().ok()?.project;
        Some(work.whole.with_open(copy))
    }

    fn member_event(&self, i: usize, event: &AgentEvent) {
        match event {
            AgentEvent::Text { text } => {
                if let Some(work) = self.work.lock().unwrap().as_mut() {
                    work.members[i].said.push_str(text);
                }
            }
            // The words before a tool are not its last ones.
            AgentEvent::Tool { .. } => {
                if let Some(work) = self.work.lock().unwrap().as_mut() {
                    work.members[i].said.clear();
                }
            }
            // It ends with its state.
            AgentEvent::Session { .. } | AgentEvent::Step | AgentEvent::Done { .. } | AgentEvent::Error { .. } => {
                return;
            }
        }
        self.shell.emit(TeamEvent::Member { member: i, event: event.clone() });
    }

    fn member_ended(&self, i: usize, event: &AgentEvent) {
        let (state, message) = match event {
            AgentEvent::Done { stopped: false } => (State::Done, None),
            AgentEvent::Error { code: ErrorCode::UsageLimit, message } => (State::Limit, Some(message.clone())),
            AgentEvent::Error { message, .. } => (State::Failed, Some(message.clone())),
            _ => (State::Stopped, None),
        };
        if let Some(work) = self.work.lock().unwrap().as_mut() {
            work.members[i].ended = Some(state);
            // Kept at once, so a crash while the others work does not lose it.
            if self.ask.mode == Mode::Looks {
                work.keep_look(i);
            }
        }
        self.shell.emit(TeamEvent::MemberState { member: i, state, message });
    }

    /// Stops one agent. What it did so far stays: a version not finished, or its part of the video.
    pub fn stop_member(&self, i: usize) {
        if let Some(work) = self.work.lock().unwrap().as_mut()
            && let Some(member) = work.members.get_mut(i)
        {
            match &member.started {
                Some(started) => started.turn.stop(),
                None => member.ended = Some(State::Stopped),
            }
        }
    }

    /// Stops them all. What they did so far is in the project, or among its versions, when this returns, and the
    /// project is unlocked. False when the agents do not work on copies now.
    pub fn stop(&self) -> bool {
        {
            let phase = self.phase.lock().unwrap();
            self.stopped.store(true, Ordering::Release);
            if *phase != Phase::Copies {
                return false;
            }
        }
        self.finish();
        true
    }

    /// As `stop`, and waits until nothing of the team is left on this computer, for an app that quits.
    pub fn quit(&self) {
        self.stop();
        let leaving = self.leaving.lock().unwrap().take();
        if let Some(leaving) = leaving {
            leaving.join().ok();
        }
    }

    /// A message the user sends while the agents work goes to each of them, also to those that start later; false when
    /// none can take it.
    pub fn steer(&self, prompt: &Message) -> bool {
        let mut work = self.work.lock().unwrap();
        let Some(work) = work.as_mut() else { return false };
        let mut taken = false;
        for member in &work.members {
            taken |= match &member.started {
                Some(started) => started.turn.steer(prompt).then(|| member.host.jobs.message()).is_some(),
                None => member.ended.is_none(),
            };
        }
        if taken {
            work.told.push(prompt.clone());
        }
        taken
    }

    /// Ends the work on copies, once: stops who still works, puts together what there is and unlocks the project.
    fn finish(&self) -> Option<Finished> {
        let _ending = self.ending.lock().unwrap();
        let mut work = self.work.lock().unwrap().take()?;
        for member in &mut work.members {
            if let Some(started) = &member.started {
                started.turn.stop();
            }
            // Its late calls are refused, so what is read below is all it did.
            member.host.stop_run().ok();
        }
        let finished = work.collect(self.ask.mode);
        if let Err(error) = work.host.session.end_run(&work.run, EndAction::Keep) {
            log::info!(target: "agent", "The agents' run had ended: {error:#}");
        }
        match self.ask.mode {
            Mode::Looks if !work.looks.is_empty() => self.shell.emit(TeamEvent::Looks { looks: work.looks.clone() }),
            Mode::Split if finished.made > 0 => self.shell.emit(TeamEvent::Together),
            _ => {}
        }
        *self.leaving.lock().unwrap() =
            std::thread::Builder::new().name("nuzky-team-end".into()).spawn(move || work.leave()).ok();
        Some(finished)
    }
}

#[derive(Default)]
struct Finished {
    /// How many agents changed something.
    made: usize,
    said: Vec<(String, String)>,
    left_out: Vec<String>,
    told: Vec<Message>,
    lost: Option<String>,
}

impl Work {
    fn project(&self, i: usize) -> Option<Project> {
        self.members[i].host.session.state().ok().map(|state| state.project).filter(|project| *project != self.base)
    }

    fn keep_look(&mut self, i: usize) {
        if self.looks.iter().any(|look| look.member == i) {
            return;
        }
        let Some(project) = self.project(i) else { return };
        let member = &self.members[i];
        let label = format!("Version {} · {}", i + 1, member.share.name);
        match self.host.session.keep_beside(&self.whole.with_open(project), &label) {
            Ok(version) => self.looks.push(Look {
                member: i,
                name: member.share.name.clone(),
                about: member.share.about.clone(),
                version: version.index,
                session: member.session.clone(),
                finished: member.ended == Some(State::Done),
            }),
            Err(error) => {
                log::error!("Keeping {label}: {error:#}");
                self.lost = Some(format!("{label} could not be kept: {error:#}"));
            }
        }
    }

    fn collect(&mut self, mode: Mode) -> Finished {
        if mode == Mode::Looks {
            (0..self.members.len()).for_each(|i| self.keep_look(i));
            self.looks.sort_by_key(|look| look.member);
            return Finished { made: self.looks.len(), lost: self.lost.take(), ..Finished::default() };
        }
        let parts: Vec<Part> = (0..self.members.len())
            .filter_map(|i| {
                let share = &self.members[i].share;
                Some(Part { name: share.name.clone(), range: share.range, project: self.project(i)? })
            })
            .collect();
        if parts.is_empty() {
            return Finished::default();
        }
        let merged = merge(&self.base, &parts).and_then(|merged| {
            let project = self.whole.with_open(merged.project);
            self.host.session.replace_in_run(&self.run, project).map(|_| merged.left_out)
        });
        match merged {
            Ok(left_out) => Finished {
                made: parts.len(),
                said: self
                    .members
                    .iter()
                    .filter(|member| !member.said.trim().is_empty())
                    .map(|member| (member.share.name.clone(), member.said.clone()))
                    .collect(),
                left_out,
                told: std::mem::take(&mut self.told),
                lost: None,
            },
            Err(error) => {
                log::error!("Putting the agents' work together: {error:#}");
                let lost = Some(format!("The agents' work could not be put together: {error:#}"));
                Finished { lost, ..Finished::default() }
            }
        }
    }

    /// Lets go of the copies: their agents and jobs first, then their files.
    fn leave(self) {
        let Work { members, copies, .. } = self;
        let mut hosts: Vec<Weak<Host>> = Vec::new();
        let turns: Vec<Turn> = members
            .into_iter()
            .filter_map(|member| {
                member.host.jobs.begin_shutdown();
                hosts.push(Arc::downgrade(&member.host));
                member.started.map(|Started { turn, with }| {
                    drop(with);
                    turn
                })
            })
            .collect();
        std::thread::scope(|scope| {
            for turn in &turns {
                scope.spawn(|| turn.end());
            }
        });
        // A session writes its file as it closes, which must not come after the folder is gone.
        let deadline = Instant::now() + Duration::from_secs(5);
        while hosts.iter().any(|host| host.strong_count() > 0) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(copies);
    }
}
