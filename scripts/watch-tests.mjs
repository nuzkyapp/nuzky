// Runs `cargo test` and stops a test that is stuck instead of waiting for the job's time limit:
// `node scripts/watch-tests.mjs cargo test ...`. A test is stuck when nothing it runs in used the processor for
// IDLE_MINUTES, or when it took LONGEST_MINUTES, which no working test does. Then it prints the test's name and where
// every thread of its program, and of the programs that one started, stands, and ends the program, so the test
// programs after it still run and the command fails.
import { execFile, spawn } from 'node:child_process';
import { existsSync } from 'node:fs';
import path from 'node:path';
import { promisify } from 'node:util';

const IDLE_MINUTES = Number(process.env.NUZKY_TEST_IDLE_MINUTES ?? 3);
const LONGEST_MINUTES = Number(process.env.NUZKY_TEST_LONGEST_MINUTES ?? 20);
const LOOK_SECONDS = 15;
/** Processor seconds a second below which a program does nothing but wait: a poll loop takes about a hundredth. */
const IDLE_SHARE = 0.05;

const windows = process.platform === 'win32';
const run = promisify(execFile);
const output = async (program, args, timeout = 60_000) => {
  const { stdout } = await run(program, args, { timeout, maxBuffer: 1 << 28, windowsHide: true }).catch((error) => ({ stdout: error.stdout || String(error) }));
  return stdout;
};

/** `[[days-]hours:]minutes:seconds`, as ps prints processor time. */
const seconds = (time) => {
  const [clock, days = '0'] = time.split('-').reverse();
  return Number(days) * 86400 + clock.split(':').reduce((sum, part) => sum * 60 + Number(part), 0);
};

/** Every process: its id, its parent's, the processor seconds it used and its command. */
async function processes() {
  if (windows) {
    const said = await output('powershell', ['-NoProfile', '-Command', 'Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId,Name,CommandLine,ExecutablePath,KernelModeTime,UserModeTime | ConvertTo-Json -Compress']);
    return JSON.parse(said).map((p) => ({ pid: p.ProcessId, parent: p.ParentProcessId, used: (p.KernelModeTime + p.UserModeTime) / 1e7, command: p.CommandLine ?? p.Name, file: p.ExecutablePath }));
  }
  const said = await output('ps', ['-axo', 'pid=,ppid=,time=,command=']);
  return [...said.matchAll(/^\s*(\d+)\s+(\d+)\s+(\S+)\s+(.*)$/gm)].map(([, pid, parent, used, command]) => ({ pid: Number(pid), parent: Number(parent), used: seconds(used), command }));
}

/** The processes under `root`, the closest first. */
function under(every, root) {
  const found = [];
  let parents = new Set([root]);
  while (parents.size > 0) {
    const children = every.filter((p) => parents.has(p.parent) && p.pid !== p.parent && !found.includes(p));
    found.push(...children);
    parents = new Set(children.map((p) => p.pid));
  }
  return found;
}

async function stacks({ pid, file }) {
  if (windows) {
    const cdb = 'C:\\Program Files (x86)\\Windows Kits\\10\\Debuggers\\x64\\cdb.exe';
    if (!existsSync(cdb)) return `No debugger at ${cdb}`;
    // The names of a program's functions are in the file beside it, where cdb looks only when told to.
    return output(cdb, [...(file ? ['-y', path.dirname(file)] : []), '-pv', '-p', String(pid), '-c', '~*kn 60; q'], 120_000);
  }
  if (process.platform === 'darwin') return output('sample', [String(pid), '2', '-mayDie']);
  if (process.env.GITHUB_ACTIONS && !existsSync('/usr/bin/gdb')) await output('sudo', ['apt-get', 'install', '-y', '-q', 'gdb'], 180_000);
  return output(process.env.GITHUB_ACTIONS ? 'sudo' : 'env', ['gdb', '-p', String(pid), '-batch', '-ex', 'thread apply all backtrace 60'], 120_000);
}

const group = (title, text) => console.log(process.env.GITHUB_ACTIONS ? `::group::${title}\n${text}\n::endgroup::` : `--- ${title}\n${text}`);

const [program, ...args] = process.argv.slice(2);
const child = spawn(program, args, { stdio: ['inherit', 'pipe', 'inherit'] });

/** When each test that takes over a minute began. libtest names a test only then, or when it is done. */
const slow = new Map();
const stuck = [];
let line = '';
child.stdout.on('data', (data) => {
  process.stdout.write(data);
  const lines = (line + data).split(/\r?\n/);
  line = lines.pop();
  for (const said of lines) {
    const [, name, late] = said.match(/^test (.+?)(?: - should panic)? (?:(has been running for over 60 seconds)|\.\.\. .*)$/) ?? [];
    if (late) slow.set(name, Date.now() - 60_000);
    else if (name) slow.delete(name);
    // The program ended, by itself or by a crash, and the next one starts.
    if (/^(running \d+ tests?|test result: )/.test(said)) slow.clear();
  }
});

/** The processor seconds used so far, at each look since a test has been running for long. */
let looks = [];
let before = new Map();
async function look() {
  if (slow.size === 0) {
    looks = [];
    return;
  }
  const family = under(await processes(), child.pid);
  const used = family.reduce((sum, p) => sum + p.used - (before.get(p.pid) ?? 0), 0);
  before = new Map(family.map((p) => [p.pid, p.used]));
  const now = { at: Date.now(), used: looks.length > 0 ? looks.at(-1).used + used : 0 };
  looks.push(now);
  // ps counts whole seconds, so only a long stretch says whether a program works.
  const since = looks.findLast((l) => now.at - l.at >= IDLE_MINUTES * 60_000);
  const idle = since && (now.used - since.used) / ((now.at - since.at) / 1000) < IDLE_SHARE;
  const longest = (now.at - Math.min(...slow.values())) / 60_000;
  if (!idle && longest < LONGEST_MINUTES) return;

  const names = [...slow].filter(([, began]) => idle || now.at - began >= LONGEST_MINUTES * 60_000).map(([name]) => name);
  const why = idle ? `did nothing for ${IDLE_MINUTES} minutes` : `took over ${LONGEST_MINUTES} minutes`;
  stuck.push(...names);
  for (const name of names) console.log(`${process.env.GITHUB_ACTIONS ? '::error::' : ''}Test ${name} is stuck: it ${why}.`);
  // On Windows rustup's cargo starts the real one, which goes on with the next test program.
  const programs = family.filter((p) => !/^"?([^"]*[\\/])?(cargo|conhost)(\.exe)?("|\s|$)/i.test(p.command));
  for (const p of programs) group(`Where ${p.pid} stands: ${p.command.slice(0, 300)}`, await stacks(p));
  for (const p of programs.toReversed()) {
    try {
      process.kill(p.pid, 'SIGKILL');
    } catch {
      // It ended with the one that started it.
    }
  }
  slow.clear();
  looks = [];
}

let done = false;
const ended = new Promise((resolve, reject) => {
  child.on('error', reject);
  child.on('close', (code) => {
    done = true;
    resolve(code ?? 1);
  });
});
while (!done) {
  let timer;
  await Promise.race([ended, new Promise((resolve) => { timer = setTimeout(resolve, LOOK_SECONDS * 1000); })]);
  clearTimeout(timer);
  if (!done) await look().catch((error) => console.error(`Watching the tests failed: ${error}`));
}
for (const name of stuck) console.log(`STUCK ${name}`);
// process.exit() would drop what is not written yet, the stacks among it.
process.exitCode = stuck.length > 0 ? 1 : await ended;
