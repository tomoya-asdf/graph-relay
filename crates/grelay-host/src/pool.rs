//! 受付と実行を分離し、同じプロファイルの処理だけを順番に実行する。
use grelay_core::{Error, J, Result, config, worker::Engine};
use std::{
    collections::HashMap,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
type Task = Box<dyn FnOnce(&mut Engine) + Send>;
struct Lane {
    sender: Option<mpsc::SyncSender<Task>>,
    handle: Option<thread::JoinHandle<()>>,
    pending: Arc<AtomicUsize>,
    pinned: Arc<AtomicBool>,
    used: Instant,
}
impl Drop for Lane {
    fn drop(&mut self) {
        self.sender.take();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}
impl Lane {
    fn new() -> Result<Self> {
        let (sender, rx) = mpsc::sync_channel::<Task>(4);
        let pending = Arc::new(AtomicUsize::new(0));
        let pinned = Arc::new(AtomicBool::new(false));
        let count = pending.clone();
        let keep = pinned.clone();
        let handle = thread::Builder::new()
            .name("profile".into())
            .spawn(move || {
                let mut engine = Engine::default();
                for task in rx {
                    task(&mut engine);
                    keep.store(engine.pinned(), SeqCst);
                    count.fetch_sub(1, SeqCst);
                }
            })?;
        Ok(Self {
            sender: Some(sender),
            handle: Some(handle),
            pending,
            pinned,
            used: Instant::now(),
        })
    }
}
#[derive(Default)]
pub struct Pool(HashMap<String, Lane>);
impl Pool {
    pub fn busy(&self) -> bool {
        self.0.values().any(|x| x.pending.load(SeqCst) > 0)
    }
    pub fn submit(
        &mut self,
        dir: &Path,
        mut p: J,
        task: impl FnOnce(&mut Engine, J) + Send + 'static,
    ) -> Result<()> {
        let name = if p.has("profile") {
            config::name(p["profile"].text()?)?.to_owned()
        } else {
            config::load(dir)?["profile"].text()?.to_owned()
        };
        p.set("profile", name.clone());
        self.0.retain(|_, l| {
            l.pending.load(SeqCst) > 0
                || l.pinned.load(SeqCst)
                || l.used.elapsed() < Duration::from_secs(300)
        });
        if !self.0.contains_key(&name) {
            if self.0.len() >= 8 {
                let key = self
                    .0
                    .iter()
                    .filter(|(_, l)| l.pending.load(SeqCst) == 0 && !l.pinned.load(SeqCst))
                    .min_by_key(|(_, l)| l.used)
                    .map(|(k, _)| k.clone())
                    .ok_or(Error::host())?;
                self.0.remove(&key);
            }
            self.0.insert(name.clone(), Lane::new()?);
        }
        let lane = self.0.get_mut(&name).unwrap();
        lane.used = Instant::now();
        lane.pending.fetch_add(1, SeqCst);
        if lane
            .sender
            .as_ref()
            .unwrap()
            .try_send(Box::new(move |e| task(e, p)))
            .is_err()
        {
            lane.pending.fetch_sub(1, SeqCst);
            return Err(Error::host());
        }
        Ok(())
    }
}
