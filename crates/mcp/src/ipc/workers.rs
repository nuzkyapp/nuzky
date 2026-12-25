use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use anyhow::{Context, Result, ensure};

pub(super) const MAX_IN_FLIGHT: usize = 4;
const MAX_WAITING: usize = 32;

type Work = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct Queue {
    running: usize,
    waiting: VecDeque<Work>,
}

/// Runs a connection's requests, `MAX_IN_FLIGHT` at once; those over wait and start in the order they came. Dropping it
/// forgets the waiting ones.
#[derive(Default)]
pub(super) struct Workers {
    threads: Vec<JoinHandle<()>>,
    queue: Arc<Mutex<Queue>>,
}

impl Workers {
    pub fn start(&mut self, work: impl FnOnce() + Send + 'static) -> Result<()> {
        let mut queue = self.queue.lock().unwrap();
        if queue.running == MAX_IN_FLIGHT {
            ensure!(
                queue.waiting.len() < MAX_WAITING,
                "REQUEST_LIMIT: at most {} requests may be in flight",
                MAX_IN_FLIGHT + MAX_WAITING
            );
            queue.waiting.push_back(Box::new(work));
            return Ok(());
        }
        self.threads.retain(|thread| !thread.is_finished());
        let shared = self.queue.clone();
        let thread = std::thread::Builder::new()
            .name("nuzky-ipc-request".into())
            .spawn(move || {
                let mut work: Work = Box::new(work);
                loop {
                    let _ = catch_unwind(AssertUnwindSafe(work));
                    let mut queue = shared.lock().unwrap();
                    let Some(next) = queue.waiting.pop_front() else {
                        queue.running -= 1;
                        return;
                    };
                    work = next;
                }
            })
            .context("IPC_UNAVAILABLE: starting request worker")?;
        queue.running += 1;
        self.threads.push(thread);
        Ok(())
    }
}

impl Drop for Workers {
    fn drop(&mut self) {
        self.queue.lock().unwrap().waiting.clear();
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn requests_over_the_limit_wait_their_turn_up_to_a_bound_and_go_with_the_connection() {
        let mut workers = Workers::default();
        let (started, starts) = mpsc::channel();
        let mut releases = Vec::new();
        for i in 0..MAX_IN_FLIGHT + MAX_WAITING {
            let (release, wait) = mpsc::channel::<()>();
            releases.push(release);
            let started = started.clone();
            workers
                .start(move || {
                    started.send(i).unwrap();
                    let _ = wait.recv();
                })
                .unwrap();
        }
        assert!(workers.start(|| panic!("must not run")).unwrap_err().to_string().starts_with("REQUEST_LIMIT"));
        let mut first: Vec<_> = (0..MAX_IN_FLIGHT).map(|_| starts.recv().unwrap()).collect();
        first.sort();
        assert_eq!(first, [0, 1, 2, 3]);
        assert!(starts.try_recv().is_err());
        for next in [4, 5] {
            releases[next - 4].send(()).unwrap();
            assert_eq!(starts.recv().unwrap(), next);
        }
        let queue = workers.queue.clone();
        let release = std::thread::spawn(move || {
            while !queue.lock().unwrap().waiting.is_empty() {
                std::thread::yield_now();
            }
            drop(releases);
        });
        drop(workers);
        release.join().unwrap();
        assert!(starts.try_recv().is_err());
    }
}
