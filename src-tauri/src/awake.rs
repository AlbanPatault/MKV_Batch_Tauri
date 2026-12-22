//! Keeps the computer from going to sleep by itself during a run. The screen may still turn off, and a sleep asked by
//! the user (menu, lid, power button) still happens.

/// The computer stays awake while this lives. Windows ties the request to the thread that made it: the guard stays on
/// the thread of the run, and the request goes with it (or with the app) in every ending.
pub struct Awake {
    _this_thread_only: std::marker::PhantomData<*const ()>,
}

#[cfg(windows)]
const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;
#[cfg(windows)]
const ES_CONTINUOUS: u32 = 0x8000_0000;

/// Gives the state asked before, 0 when Windows refused.
#[cfg(windows)]
fn set(state: u32) -> u32 {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetThreadExecutionState(flags: u32) -> u32;
    }
    // SAFETY: takes and returns plain flags
    unsafe { SetThreadExecutionState(state) }
}

pub fn hold() -> Awake {
    #[cfg(windows)]
    set(ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
    Awake { _this_thread_only: std::marker::PhantomData }
}

impl Drop for Awake {
    fn drop(&mut self) {
        #[cfg(windows)]
        set(ES_CONTINUOUS);
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn asks_for_the_system_only_and_releases_it() {
        const ES_DISPLAY_REQUIRED: u32 = 0x0000_0002;
        let awake = hold();
        // Setting the same state again tells the one in force
        let during = set(ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
        assert_eq!(during & (ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED), ES_SYSTEM_REQUIRED);
        drop(awake);
        assert_eq!(set(ES_CONTINUOUS) & ES_SYSTEM_REQUIRED, 0);
    }
}
