//! Agents that work on copies of one project at the same time take turns with what loads the computer: rendering
//! frames, recognising speech, looking for faces and exporting.
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

#[derive(Default)]
struct Line {
    next: u64,
    waiting: VecDeque<u64>,
    busy: usize,
}

/// How many of the copies' heavy pieces of work run at once, first come first served.
pub struct Queue {
    line: Mutex<Line>,
    moved: Condvar,
    slots: usize,
}

impl Queue {
    pub fn new(slots: usize) -> Arc<Self> {
        Arc::new(Self { line: Mutex::default(), moved: Condvar::new(), slots: slots.max(1) })
    }

    /// Two at a time on a computer with 16 threads or more, else one, so the editor stays smooth.
    pub fn for_this_computer() -> Arc<Self> {
        Self::new(if std::thread::available_parallelism().map_or(1, usize::from) >= 16 { 2 } else { 1 })
    }
}

/// One copy's place in the queue; `on_wait` hears when its work starts and stops waiting for a turn.
#[derive(Clone)]
pub struct Turns {
    queue: Arc<Queue>,
    on_wait: Arc<dyn Fn(bool) + Send + Sync>,
}

/// Work that has its turn, until it is dropped.
pub struct Turn(Arc<Queue>);

impl Drop for Turn {
    fn drop(&mut self) {
        self.0.line.lock().unwrap().busy -= 1;
        self.0.moved.notify_all();
    }
}

thread_local! {
    /// The turn the work on this thread holds, for `let_go`.
    static HELD: RefCell<Option<(Turns, Turn)>> = const { RefCell::new(None) };
}

/// This thread has its turn, until this is dropped.
pub struct Holding(());

impl Drop for Holding {
    fn drop(&mut self) {
        HELD.take();
    }
}

/// Runs `wait`, which waits for work that may need a turn itself, without the turn this thread holds. Work that held
/// its turn meanwhile would wait for what stands in line behind it. When `goes_on` says there is work to do after it, it
/// gets the next free turn; else, as when the wait ran out, it ends at once rather than stand in line to say so.
pub fn let_go<T>(stopped: impl Fn() -> bool, wait: impl FnOnce() -> T, goes_on: impl FnOnce(&T) -> bool) -> T {
    let Some((turns, turn)) = HELD.take() else { return wait() };
    drop(turn);
    let waited = wait();
    if goes_on(&waited)
        && let Some(turn) = turns.stand(true, stopped)
    {
        HELD.set(Some((turns, turn)));
    }
    waited
}

impl Turns {
    pub fn new(queue: Arc<Queue>, on_wait: impl Fn(bool) + Send + Sync + 'static) -> Self {
        Self { queue, on_wait: Arc::new(on_wait) }
    }

    /// As `take`, for work on this thread, which `let_go` frees while it waits.
    pub fn hold(&self, stopped: impl Fn() -> bool) -> Option<Holding> {
        let turn = self.take(stopped)?;
        HELD.set(Some((self.clone(), turn)));
        Some(Holding(()))
    }

    /// Waits for a turn; None once `stopped` says the work is no longer wanted.
    pub fn take(&self, stopped: impl Fn() -> bool) -> Option<Turn> {
        self.stand(false, stopped)
    }

    /// `take`, `first` before all who wait.
    fn stand(&self, first: bool, stopped: impl Fn() -> bool) -> Option<Turn> {
        let queue = &self.queue;
        let mut line = queue.line.lock().unwrap();
        let ticket = line.next;
        line.next += 1;
        match first {
            true => line.waiting.push_front(ticket),
            false => line.waiting.push_back(ticket),
        }
        let mut told = false;
        let turn = loop {
            if stopped() {
                line.waiting.retain(|&t| t != ticket);
                break None;
            }
            if line.busy < queue.slots && line.waiting.front() == Some(&ticket) {
                line.waiting.pop_front();
                line.busy += 1;
                break Some(Turn(queue.clone()));
            }
            if !told {
                told = true;
                drop(line);
                (self.on_wait)(true);
                line = queue.line.lock().unwrap();
                continue;
            }
            line = queue.moved.wait_timeout(line, Duration::from_millis(100)).unwrap().0;
        };
        drop(line);
        queue.moved.notify_all();
        if told {
            (self.on_wait)(false);
        }
        turn
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    #[test]
    fn work_of_five_copies_takes_turns_and_a_stopped_one_leaves_the_line() {
        let queue = Queue::new(2);
        let (running, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let workers: Vec<_> = (0..5)
            .map(|_| {
                let turns = Turns::new(queue.clone(), |_| {});
                let (running, most) = (running.clone(), most.clone());
                std::thread::spawn(move || {
                    let _turn = turns.take(|| false).unwrap();
                    most.fetch_max(running.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(30));
                    running.fetch_sub(1, Ordering::SeqCst);
                })
            })
            .collect();
        workers.into_iter().for_each(|worker| worker.join().unwrap());
        assert_eq!(most.load(Ordering::SeqCst), 2);

        let one = Queue::new(1);
        let waits = Arc::new(Mutex::new(Vec::new()));
        let heard = waits.clone();
        let held = Turns::new(one.clone(), |_| {}).take(|| false).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let waiting = std::thread::spawn(move || {
            let turns = Turns::new(one, move |waits| heard.lock().unwrap().push(waits));
            let stopped = turns.take(|| stopping.load(Ordering::SeqCst)).is_none();
            (stopped, turns)
        });
        while waits.lock().unwrap().is_empty() {
            std::thread::sleep(Duration::from_millis(5));
        }
        stop.store(true, Ordering::SeqCst);
        let (stopped, turns) = waiting.join().unwrap();
        assert!(stopped);
        assert_eq!(*waits.lock().unwrap(), [true, false]);
        drop(held);
        assert!(turns.take(|| false).is_some(), "the one that left does not hold up the line");
    }

    #[test]
    fn work_that_waits_for_a_job_of_its_own_lets_the_job_have_its_turn() {
        let turns = Turns::new(Queue::new(1), |_| {});
        let holding = turns.hold(|| false).unwrap();
        let job = turns.clone();
        let work = move || std::thread::spawn(move || job.take(|| false).is_some()).join().unwrap();
        assert!(let_go(|| false, work, |done| *done));
        let line = || turns.queue.line.lock().unwrap().busy;
        assert_eq!(line(), 1, "it has its turn again");
        let long = std::cell::RefCell::new(None);
        let job = turns.clone();
        let_go(|| false, || *long.borrow_mut() = job.take(|| false), |()| false);
        assert_eq!(line(), 1, "a wait that ran out does not stand in line behind the job");
        drop(long);
        drop(holding);
        assert_eq!(line(), 0);
    }
}
