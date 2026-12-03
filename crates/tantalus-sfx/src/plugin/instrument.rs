//! Feature `instrument` (test-only): what the translated plugin spends its
//! time on and what it reaches.
//!
//! - Profile: every translated function opens a [`Scope`] on entry
//!   (`sfx_fn!` in `rt.rs`), which counts its calls, its total time (the
//!   outermost call only, so recursion is not counted twice) and its own
//!   time (less the functions it calls). Times are TSC ticks
//!   ([`ticks_per_second`]).
//! - Coverage: the interpreter's opcode indices (`PsxInterpreterRunStep`),
//!   the native call numbers (`SfxScriptDispatch`), the GTE commands
//!   (`PsxInterpreterRunGteCommand`) and the host callback commands.
//!
//! The counts are per thread: run the plugin and read them on one thread.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

/// One translated function's counters (a `static` per function).
pub struct Slot {
    pub name: &'static str,
    registered: AtomicBool,
    depth: AtomicU64,
    calls: AtomicU64,
    total: AtomicU64,
    own: AtomicU64,
}

impl Slot {
    pub const fn new(name: &'static str) -> Self {
        Self {
            name,
            registered: AtomicBool::new(false),
            depth: AtomicU64::new(0),
            calls: AtomicU64::new(0),
            total: AtomicU64::new(0),
            own: AtomicU64::new(0),
        }
    }
}

static SLOTS: Mutex<Vec<&'static Slot>> = Mutex::new(Vec::new());

#[derive(Default)]
struct Coverage {
    opcodes: BTreeMap<u16, u64>,
    native: BTreeMap<i32, u64>,
    gte: BTreeMap<i32, u64>,
    callbacks: BTreeMap<u8, u64>,
}

thread_local! {
    /// Open scopes: start tick and the time spent in callees.
    static STACK: RefCell<Vec<(u64, u64)>> = const { RefCell::new(Vec::new()) };
    static COVERAGE: RefCell<Coverage> = RefCell::new(Coverage::default());
}

#[inline]
fn now() -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        // SAFETY: RDTSC has no preconditions on x86_64.
        unsafe { core::arch::x86_64::_rdtsc() }
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        use std::sync::OnceLock;
        static START: OnceLock<std::time::Instant> = OnceLock::new();
        START
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_nanos() as u64
    }
}

/// Ticks of [`now`] per second, measured once over 100 ms.
pub fn ticks_per_second() -> f64 {
    use std::sync::OnceLock;
    static RATE: OnceLock<f64> = OnceLock::new();
    *RATE.get_or_init(|| {
        let (t0, c0) = (std::time::Instant::now(), now());
        std::thread::sleep(std::time::Duration::from_millis(100));
        let (t1, c1) = (std::time::Instant::now(), now());
        (c1 - c0) as f64 / (t1 - t0).as_secs_f64()
    })
}

/// An open call of a translated function; closes on drop.
pub struct Scope(&'static Slot);

impl Scope {
    #[inline(never)]
    pub fn enter(slot: &'static Slot) -> Self {
        if !slot.registered.load(Relaxed) {
            slot.registered.store(true, Relaxed);
            SLOTS.lock().unwrap_or_else(|e| e.into_inner()).push(slot);
        }
        slot.depth.store(slot.depth.load(Relaxed) + 1, Relaxed);
        STACK.with(|stack| stack.borrow_mut().push((now(), 0)));
        Self(slot)
    }
}

impl Drop for Scope {
    #[inline(never)]
    fn drop(&mut self) {
        let end = now();
        let slot = self.0;
        STACK.with(|stack| {
            let mut stack = stack.borrow_mut();
            let Some((start, inner)) = stack.pop() else {
                return;
            };
            let spent = end.wrapping_sub(start);
            slot.calls.store(slot.calls.load(Relaxed) + 1, Relaxed);
            slot.own.store(
                slot.own.load(Relaxed) + spent.saturating_sub(inner),
                Relaxed,
            );
            let depth = slot.depth.load(Relaxed);
            if depth == 1 {
                slot.total.store(slot.total.load(Relaxed) + spent, Relaxed);
            }
            slot.depth.store(depth.saturating_sub(1), Relaxed);
            if let Some(parent) = stack.last_mut() {
                parent.1 += spent;
            }
        });
    }
}

pub fn opcode(index: u16) {
    COVERAGE.with(|c| *c.borrow_mut().opcodes.entry(index).or_default() += 1);
}

pub fn native(call: i32) {
    COVERAGE.with(|c| *c.borrow_mut().native.entry(call).or_default() += 1);
}

pub fn gte(command: i32) {
    COVERAGE.with(|c| *c.borrow_mut().gte.entry(command).or_default() += 1);
}

pub fn callback(code: i32) {
    let command = (code as u32 >> 24) as u8;
    COVERAGE.with(|c| *c.borrow_mut().callbacks.entry(command).or_default() += 1);
}

/// One function's profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionTime {
    pub name: &'static str,
    pub calls: u64,
    /// Ticks from entry to return (outermost calls only).
    pub total: u64,
    /// Ticks less the time in translated callees.
    pub own: u64,
}

/// What ran since the last [`reset`].
#[derive(Debug, Clone, Default)]
pub struct Counts {
    pub functions: Vec<FunctionTime>,
    pub opcodes: BTreeMap<u16, u64>,
    pub native: BTreeMap<i32, u64>,
    pub gte: BTreeMap<i32, u64>,
    pub callbacks: BTreeMap<u8, u64>,
}

/// Clears every counter.
pub fn reset() {
    for slot in SLOTS.lock().unwrap_or_else(|e| e.into_inner()).iter() {
        slot.calls.store(0, Relaxed);
        slot.total.store(0, Relaxed);
        slot.own.store(0, Relaxed);
    }
    COVERAGE.with(|c| *c.borrow_mut() = Coverage::default());
}

/// The counters now: functions that ran, by own time, most first.
pub fn counts() -> Counts {
    let mut functions: Vec<FunctionTime> = SLOTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .filter(|slot| slot.calls.load(Relaxed) > 0)
        .map(|slot| FunctionTime {
            name: slot.name,
            calls: slot.calls.load(Relaxed),
            total: slot.total.load(Relaxed),
            own: slot.own.load(Relaxed),
        })
        .collect();
    functions.sort_by(|a, b| b.own.cmp(&a.own).then(a.name.cmp(b.name)));
    COVERAGE.with(|c| {
        let c = c.borrow();
        Counts {
            functions,
            opcodes: c.opcodes.clone(),
            native: c.native.clone(),
            gte: c.gte.clone(),
            callbacks: c.callbacks.clone(),
        }
    })
}
