//! The frames of a finished export that go beside its answer. An agent looks at them next every time, and a look of its
//! own sends the whole conversation again. See docs/AI-ARCHITECTURE.md, What a request costs.
use super::*;

/// The most pages of `check.frame_time_us` an answer brings. Only a file with many findings has more.
const MOST_PAGES: usize = 3;

/// What `inspect_frames` is asked for the frames of the export `job`, a call for each page; none while it runs.
pub(crate) fn looks(job: &Value, width: Option<u32>) -> Vec<Value> {
    let pages = job["result"]["check"]["frame_time_us"].as_array();
    if job["kind"] != "export" || job["status"] != "done" {
        return Vec::new();
    }
    let look = |times| json!({"export_job_id": job["job_id"], "times_us": times, "width": width});
    pages.into_iter().flatten().take(MOST_PAGES).map(look).collect()
}

/// `answer` with the pictures of the first pages of its export's frames, saying which those are and what else the agent
/// has to know to see them.
pub(crate) fn beside(mut answer: Value, pages: Vec<CallToolResult>, and: &str) -> CallToolResult {
    if pages.is_empty() {
        return CallToolResult::structured(answer);
    }
    let job = if answer["export"].is_object() { &answer["export"] } else { &answer };
    let all = job["result"]["check"]["frame_time_us"].as_array().map_or(0, Vec::len);
    let shown = match pages.len() {
        shown if shown == all => "every page".to_owned(),
        shown => format!("only the first {shown} of the {all} pages"),
    };
    answer["frames"] = json!(format!("the pictures show {shown} of check.frame_time_us, from the exported file{and}"));
    let pictures = pages.into_iter().flat_map(|page| page.content).filter(|part| part.as_image().is_some());
    // Structured content would hide the pictures from clients that read only that.
    CallToolResult::success(std::iter::once(ContentBlock::text(answer.to_string())).chain(pictures).collect())
}
