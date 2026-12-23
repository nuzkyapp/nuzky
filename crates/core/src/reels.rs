//! Making the reels the user picked from a long video, the same way agents do with make_reels: each moment becomes its
//! own project beside it, and the long video marks them made as one undo step.

use anyhow::Result;
use nuzky_engine::edit::EditCmd;
use nuzky_engine::model::ReelCandidate;
use nuzky_mcp::reels::{self, Finish, Framing, MadeReel};
use nuzky_mcp::transcript;
use nuzky_session::{Expect, SessionState, host::Host};

/// The reel candidate `id` moved to start at word `from` and end at word `to` of the open project.
pub fn bounds(host: &Host, id: &str, from: usize, to: usize) -> Result<ReelCandidate> {
    let state = host.session.state()?;
    let derived = transcript::derive(&state.project, &host.transcripts)?;
    reels::bounds(&state.project, &derived, id, from, to)
}

/// Writes the reels, calling `step` before each, then hands the edit that marks them made to `apply`, under the
/// revision `state` was read at; when it is refused, the reels go again.
pub fn make(
    host: &Host,
    state: &SessionState,
    ids: &[String],
    (framing, finish): (Framing, Finish),
    step: &mut dyn FnMut(usize) -> Result<()>,
    cancelled: &dyn Fn() -> bool,
    apply: impl FnOnce(Vec<EditCmd>, Expect) -> Result<()>,
) -> Result<Vec<MadeReel>> {
    anyhow::ensure!(state.open_run.is_none(), "RUN_ACTIVE: stop the open run before editing");
    let derived = transcript::derive(&state.project, &host.transcripts)?;
    let stored = (&host.transcripts, host.cache_dir.as_path());
    let path = host.session.path();
    let (made, edits) = reels::make(&path, &state.project, &derived, ids, framing, finish, stored, step, cancelled)?;
    let expect = state.unchanged();
    if let Err(error) = apply(edits, expect) {
        let now = host.session.state_on(state.project.open_timeline().0).or_else(|_| host.session.state())?;
        reels::forget(&made, &now.project);
        return Err(error);
    }
    Ok(made)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nuzky_engine::model::ReelStatus;
    use nuzky_mcp::reels::ReelProposal;
    use nuzky_session::EndAction;

    /// The app makes a reel as agents do, as one undo step, and never while an agent's run holds the project.
    #[test]
    fn the_app_makes_a_reel_as_one_undo_and_never_during_a_run() {
        let (dir, host) = crate::transcript::fixtures::fixture();
        let state = host.session.state().unwrap();
        let derived = transcript::derive(&state.project, &host.transcripts).unwrap();
        let proposal = ReelProposal { from: 2, to: 4, title: "Middle".into(), why: String::new(), score: 0.5 };
        let max = reels::DEFAULT_MAX_DURATION_US;
        let candidates = reels::plan(&state.project, &derived, &[proposal], max, transcript::DEFAULT_PAUSE_US).unwrap();
        let proposed = EditCmd::SetReelCandidates { candidates: candidates.clone() };
        host.session.edit(vec![proposed], None, Expect::default()).unwrap();
        let ids = vec![candidates[0].id.clone()];
        let reel = dunce::canonicalize(&dir).unwrap().join("project-reel-1.nuzky");

        let make = || {
            let state = host.session.state().unwrap();
            super::make(
                &host,
                &state,
                &ids,
                (Framing::Crop, Finish::default()),
                &mut |_| Ok(()),
                &|| false,
                |edits, expect| host.session.edit(edits, None, expect).map(|_| ()),
            )
        };
        let run = host.session.begin_run("Agent".into()).unwrap();
        let refused = make().unwrap_err().to_string();
        assert!(refused.starts_with("RUN_ACTIVE"), "{refused}");
        assert!(!reel.exists(), "a reel the project does not name was left behind");
        host.session.end_run(&run.run_id, EndAction::Keep).unwrap();

        let made = make().unwrap();
        assert_eq!(made[0].path, reel);
        let status = |host: &Host| host.session.state().unwrap().project.reel_candidates[0].status;
        assert_eq!(status(&host), ReelStatus::Made);
        // What the user never changed is no cut of theirs, so the style must tell it from one.
        let opened = nuzky_session::store::open(&reel, None).unwrap();
        let (as_made, before) = opened.run_versions().unwrap().unwrap();
        assert!(as_made == opened.state().unwrap().project && before.is_none());
        drop(opened);
        host.session.undo().unwrap();
        assert_eq!(status(&host), ReelStatus::Proposed);
        assert!(reel.is_file());
        drop(host);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
