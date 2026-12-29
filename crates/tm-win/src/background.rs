//! 快照只送出有上限的工作，並取已完成的結果。慢查詢期間不持有佇列鎖。

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::Hash;
use std::sync::mpsc::{Receiver, sync_channel};
use std::sync::{Arc, Condvar, Mutex};
#[cfg(test)]
use std::time::{Duration, Instant};

struct Queue<I> {
    jobs: VecDeque<I>,
    closed: bool,
}

pub struct Worker<I, O> {
    queue: Arc<(Mutex<Queue<I>>, Condvar)>,
    results: Receiver<O>,
    capacity: usize,
}

impl<I: Send + 'static, O: Send + 'static> Worker<I, O> {
    pub fn new<F, R>(threads: usize, capacity: usize, init: F) -> Self
    where
        F: Fn() -> R + Send + Sync + 'static,
        R: FnMut(I) -> O,
    {
        let queue = Arc::new((
            Mutex::new(Queue {
                jobs: VecDeque::new(),
                closed: false,
            }),
            Condvar::new(),
        ));
        let (send, results) = sync_channel(capacity);
        let init = Arc::new(init);
        for _ in 0..threads {
            let (queue, send, init) = (queue.clone(), send.clone(), init.clone());
            std::thread::spawn(move || {
                let (lock, ready) = &*queue;
                let mut run = init();
                loop {
                    let mut state = ready
                        .wait_while(lock.lock().unwrap(), |q| q.jobs.is_empty() && !q.closed)
                        .unwrap();
                    if state.closed {
                        break;
                    }
                    let job = state.jobs.pop_front().unwrap();
                    drop(state);
                    if send.send(run(job)).is_err() {
                        break;
                    }
                }
            });
        }
        Self {
            queue,
            results,
            capacity,
        }
    }

    pub fn submit(&self, job: I) -> bool {
        let (lock, ready) = &*self.queue;
        let mut state = lock.lock().unwrap();
        if state.jobs.len() >= self.capacity {
            return false;
        }
        state.jobs.push_back(job);
        ready.notify_one();
        true
    }

    pub fn poll(&self) -> Option<O> {
        self.results.try_recv().ok()
    }

    #[cfg(test)]
    pub fn wait(&self, limit: Duration) -> Option<O> {
        self.results.recv_timeout(limit).ok()
    }

    pub fn retain(&self, keep: impl FnMut(&I) -> bool) {
        self.queue.0.lock().unwrap().jobs.retain(keep);
    }
}

impl<I, O> Drop for Worker<I, O> {
    fn drop(&mut self) {
        let (lock, ready) = &*self.queue;
        let mut state = lock.lock().unwrap();
        state.closed = true;
        state.jobs.clear();
        ready.notify_all();
    }
}

type JobWorker<K, V> = Worker<K, (K, V)>;

/// 本機和遠端分開排隊，同一路徑的工作可共用。
pub struct Cache<K, V> {
    local: JobWorker<K, V>,
    remote: JobWorker<K, V>,
    pending: HashSet<K>,
    done: HashMap<K, V>,
}

impl<K: Clone + Eq + Hash + Send + 'static, V: Send + 'static> Cache<K, V> {
    pub fn new<F, R>(init: F) -> Self
    where
        F: Fn() -> R + Send + Sync + 'static,
        R: FnMut(&K) -> V,
    {
        let init = Arc::new(init);
        let worker = |count| {
            let init = init.clone();
            Worker::new(count, 128, move || {
                let mut run = init();
                move |key: K| {
                    let value = run(&key);
                    (key, value)
                }
            })
        };
        Self {
            local: worker(2),
            remote: worker(2),
            done: HashMap::new(),
            pending: HashSet::new(),
        }
    }

    pub fn poll(&mut self) {
        while let Some((key, value)) = self.local.poll().or_else(|| self.remote.poll()) {
            if self.pending.remove(&key) {
                self.done.insert(key, value);
            }
        }
    }

    pub fn get(&mut self, key: &K, remote: bool) -> Option<&V> {
        if !self.done.contains_key(key) && !self.pending.contains(key) {
            let worker = if remote { &self.remote } else { &self.local };
            if worker.submit(key.clone()) {
                self.pending.insert(key.clone());
            }
        }
        self.done.get(key)
    }

    #[cfg(test)]
    pub fn wait(&mut self, limit: Duration) {
        let end = Instant::now() + limit;
        self.poll();
        while !self.pending.is_empty() {
            let Some(left) = end.checked_duration_since(Instant::now()) else {
                break;
            };
            if let Some((key, value)) = self.local.wait(left.min(Duration::from_millis(5)))
                && self.pending.remove(&key)
            {
                self.done.insert(key, value);
            }
            self.poll();
        }
    }

    pub fn retain(&mut self, used: &HashSet<K>) {
        self.local.retain(|key| used.contains(key));
        self.remote.retain(|key| used.contains(key));
        self.pending.retain(|key| used.contains(key));
        self.done.retain(|key, _| used.contains(key));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Barrier, mpsc};

    #[test]
    fn stopped_worker_does_not_run_queued_jobs_and_queue_is_bounded() {
        let (entered, running) = mpsc::channel();
        let gate = Arc::new(Barrier::new(2));
        let worker = Worker::new(1, 1, {
            let gate = gate.clone();
            move || {
                let (entered, gate) = (entered.clone(), gate.clone());
                move |job| {
                    entered.send(job).unwrap();
                    gate.wait();
                }
            }
        });
        assert!(worker.submit(1));
        assert_eq!(running.recv_timeout(Duration::from_secs(2)).unwrap(), 1);
        assert!(worker.submit(2));
        assert!(!worker.submit(3));
        worker.retain(|&job| job != 2);
        assert!(worker.submit(3));
        drop(worker);
        gate.wait();
        assert_eq!(
            running.recv_timeout(Duration::from_secs(2)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
    }
}
