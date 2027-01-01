// ---- `Process.asked_to_stop` there
//
// A thread waits for the signal as a program without a crate does, and wakes all that asked.

type Asker = Mutex<Option<Waker>>;

static IS_ASKED: AtomicBool = AtomicBool::new(false);
static ASKERS: Mutex<Vec<std::sync::Weak<Asker>>> = Mutex::new(Vec::new());

fn wait_for_signal() {
    super::run(super::net_asked_to_stop());
    IS_ASKED.store(true, Order::Relaxed);
    let all = std::mem::take(&mut *ASKERS.lock().expect("nothing panics there"));

    for asker in all.iter().filter_map(std::sync::Weak::upgrade) {
        asker.lock().expect("nothing panics there").take().into_iter().for_each(Waker::wake);
    }
}

pub async fn net_asked_to_stop() {
    static LOOKS: std::sync::Once = std::sync::Once::new();
    LOOKS.call_once(|| {
        // A signal can come before the thread runs.
        _ = super::listened();
        drop(std::thread::spawn(wait_for_signal));
    });

    let asker = Arc::<Asker>::default();
    {
        let mut all = ASKERS.lock().expect("nothing panics there");
        all.retain(|asker| asker.strong_count() > 0);
        all.push(Arc::downgrade(&asker));
    }

    // The lock of the waker says which one came first, if both do this at once.
    from_rust(poll_fn(|context| {
        *asker.lock().expect("nothing panics there") = Some(context.waker().clone());
        if IS_ASKED.load(Order::Relaxed) { Poll::Ready(()) } else { Poll::Pending }
    }))
    .await
}
