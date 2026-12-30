// Runs the jobs of a finished GitHub Actions run again that failed only because GitHub had no machine for them or lost
// it, each at most twice: `node scripts/retry-lost-jobs.mjs <run id> [--dry-run]`. retry.yml calls it. Jobs that failed
// by themselves are left as they are, so their failure stays in the run.
import { execFileSync } from 'node:child_process';
import { appendFileSync } from 'node:fs';

const LOST = /not acquired by Runner|lost communication with the server|received a shutdown signal/i;
const TIMED_OUT = /exceeded the maximum execution time/i;
const RETRIES = 2;

const [runId, flag] = process.argv.slice(2);
const repo = process.env.GH_REPO ?? 'nuzkyapp/nuzky';
const gh = (...args) => execFileSync('gh', args, { encoding: 'utf8', maxBuffer: 1 << 28 });
const pages = (path) => JSON.parse(gh('api', '--paginate', '--slurp', path));
const say = (line) => {
  console.log(line);
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${line}\n\n`);
};

const errors = (job) => pages(`${new URL(job.check_run_url).pathname.slice(1)}/annotations`).flat()
  .filter((a) => a.annotation_level === 'failure').map((a) => a.message);
const lostReason = (job) => job.steps.some((step) => step.conclusion === 'failure') ? undefined : errors(job).find((message) => LOST.test(message));

/** The times each job ran, by its name. A job that did not run again is in the later attempts as a copy that starts at
 * the same time and has lost its annotations, so the first says why it failed. Only the last can run again. */
function executions(jobs) {
  const byName = Map.groupBy(jobs.toSorted((a, b) => a.id - b.id), (job) => job.name);
  return [...byName.values()].map((same) => [...Map.groupBy(same, (job) => job.started_at).values()]
    .map((copies) => ({ ...copies[0], newest: copies.at(-1).id })));
}

const run = JSON.parse(gh('api', `repos/${repo}/actions/runs/${runId}`));
const jobs = pages(`repos/${repo}/actions/runs/${runId}/jobs?filter=all&per_page=100`).flatMap((page) => page.jobs);
const failed = (job) => job.conclusion === 'failure' || job.conclusion === 'cancelled';
// Checks (checks.yml) only repeats that another job failed, and runs again with it.
const repeats = (job) => job.steps.some((step) => step.name === 'Every part passed' && step.conclusion === 'failure');

say(`Run ${runId}, attempt ${run.run_attempt}`);
const again = [];
let left = 0;
let stopped = false;
for (const times of executions(jobs)) {
  const last = times.at(-1);
  if (!failed(last) || repeats(last)) continue;
  const reason = lostReason(last);
  if (!reason) {
    left += 1;
    // Whether someone or `concurrency` cancelled the run shows only here: GitHub calls one that lost machines cancelled
    // too.
    const cancelled = last.conclusion === 'cancelled' && !errors(last).some((message) => TIMED_OUT.test(message));
    stopped ||= cancelled;
    say(`- ${last.name}: ${cancelled ? 'was cancelled' : 'failed by itself, so it stays as it is'}.`);
    continue;
  }
  const losses = times.filter((job) => failed(job) && lostReason(job)).length;
  if (losses > RETRIES) {
    left += 1;
    say(`- ${last.name}: lost its machine ${losses} times, so it is not run again. ${reason}`);
  } else {
    again.push({ job: last, losses });
    say(`- ${last.name}: ${reason}`);
  }
}

const rerun = (...args) => flag === '--dry-run' ? say(`Would run: gh run rerun ${args.join(' ')}`) : gh('run', 'rerun', ...args, '--repo', repo);
if (again.length === 0) {
  say('Nothing to run again.');
} else if (run.conclusion === 'cancelled' && !jobs.some((job) => job.run_attempt === run.run_attempt)) {
  say('Not running anything again: the last attempt was cancelled before it started.');
} else if (stopped) {
  say('Not running anything again: the run was cancelled.');
} else if (left === 0) {
  rerun(runId, '--failed');
  say('Running the failed jobs again: every one of them lost its machine.');
} else {
  // GitHub runs either all failed jobs again or one, and no other until the run has finished. Then this workflow
  // starts again and takes the next.
  const [{ job }] = again.toSorted((a, b) => a.losses - b.losses);
  rerun('--job', String(job.newest));
  say(`Running ${job.name} again${again.length > 1 ? `, then the ${again.length - 1} left, one after the other` : ''}.`);
}
