//! Tracy for `pnpm profile`, behind the `profiling` feature: the client, allocation tracking, and
//! plots of what zones can't show (panes, the heap, allocations, terminal output). Zones themselves
//! come from the `profiling` crate, in every crate; GPUI marks each frame it presents.
//!
//! Without the feature every function here is empty and inlined away, so callers need no `cfg`.

#[cfg(feature = "profiling")]
mod on {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
    use std::time::Duration;

    /// Bytes the heap holds, allocations since start, and how many of those the main thread made
    /// (that is where frames are drawn), counted for the plots and the run's summary.
    static LIVE: AtomicUsize = AtomicUsize::new(0);
    static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
    static MAIN_ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
    static PANES: AtomicUsize = AtomicUsize::new(0);

    thread_local! {
        // No destructor, so reading it never fails, not even while the thread ends.
        static ON_MAIN: Cell<bool> = const { Cell::new(false) };
    }

    /// The system's allocator, counting as it goes.
    pub struct Counting;

    #[expect(unsafe_code, reason = "a global allocator is an unsafe trait; this one only counts and hands on")]
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            note(layout.size());
            // SAFETY: the caller's layout goes on to the system's allocator unchanged.
            unsafe { System.alloc(layout) }
        }

        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            note(layout.size());
            // SAFETY: as `alloc`.
            unsafe { System.alloc_zeroed(layout) }
        }

        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            note(0);
            LIVE.fetch_add(new_size, Ordering::Relaxed);
            LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
            // SAFETY: `ptr` and `layout` are the caller's, from this allocator.
            unsafe { System.realloc(ptr, layout, new_size) }
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
            // SAFETY: `ptr` and `layout` are the caller's, from this allocator.
            unsafe { System.dealloc(ptr, layout) }
        }
    }

    fn note(size: usize) {
        LIVE.fetch_add(size, Ordering::Relaxed);
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        if ON_MAIN.with(Cell::get) {
            MAIN_ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
    }

    // Every allocation and free also goes to Tracy (its Memory view), without call stacks, which
    // would cost more than the work being measured.
    #[global_allocator]
    static ALLOCATOR: tracy_client::ProfiledAllocator<Counting> = tracy_client::ProfiledAllocator::new(Counting, 0);

    pub fn start() {
        let client = tracy_client::Client::start();
        client.set_thread_name("main");
        ON_MAIN.with(|on| on.set(true));
        std::thread::Builder::new().name("profiling-plots".into()).spawn(plot).expect("the plotting thread starts");
    }

    pub fn panes(count: usize) {
        PANES.store(count, Ordering::Relaxed);
    }

    /// Ten times a second, the plots; once a second, a message with the totals so far, which
    /// `tracy-csvexport -m` reads back for the run's summary.
    #[expect(clippy::cast_precision_loss, reason = "plotted numbers, far below 2^52")]
    fn plot() {
        let client = tracy_client::Client::running().expect("started before the plots");
        let mut last = (0, 0, akyba_terminal::element::stats::output_bytes());
        let mut tick = 0u64;
        loop {
            tick += 1;
            std::thread::sleep(Duration::from_millis(100));
            let allocations = ALLOCATIONS.load(Ordering::Relaxed);
            let main = MAIN_ALLOCATIONS.load(Ordering::Relaxed);
            let output = akyba_terminal::element::stats::output_bytes();
            let live = LIVE.load(Ordering::Relaxed);
            client.plot(tracy_client::plot_name!("heap MB"), live as f64 / 1_048_576.0);
            client.plot(tracy_client::plot_name!("allocations/s"), (allocations - last.0) as f64 * 10.0);
            client.plot(tracy_client::plot_name!("main thread allocations/s"), (main - last.1) as f64 * 10.0);
            client.plot(tracy_client::plot_name!("terminal output KB/s"), (output - last.2) as f64 / 102.4);
            client.plot(tracy_client::plot_name!("panes"), PANES.load(Ordering::Relaxed) as f64);
            last = (allocations, main, output);
            if tick.is_multiple_of(10) {
                client.message(
                    &format!(
                        "stats allocations={allocations} main_allocations={main} heap_bytes={live} \
                         terminal_bytes={output} panes={}",
                        PANES.load(Ordering::Relaxed)
                    ),
                    0,
                );
            }
        }
    }
}

/// Starts Tracy's client and the plots; first thing in `main`, before any zone.
#[inline]
pub fn start() {
    #[cfg(feature = "profiling")]
    on::start();
}

/// How many panes the window shows, for the "panes" plot.
#[inline]
#[cfg_attr(not(feature = "profiling"), expect(unused_variables, reason = "plotted only when profiling"))]
pub fn panes(count: usize) {
    #[cfg(feature = "profiling")]
    on::panes(count);
}
