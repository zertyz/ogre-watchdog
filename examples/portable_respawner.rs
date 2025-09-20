//! Builds on top of the dead-letter list example `scheduled_job_deadletter`
//! and demonstrates how to avoid an external job supervisor / re-spawner in POSIX and Windows,
//! so that the process can be executed a single time, yet restarted multiple times.
//!
//! From the `scheduled_job_deadletter` docs:
//! Demonstrates how to implement a dead-letter list and
//! how to exclude events that causes batch processors / scheduled jobs to degrade
//! or fail on previous runs.
//!
//! The following command should be used to execute this example:
//! ```nocompile
//! rm /tmp/portable_respawner.deadletter; ./target/debug/examples/portable_respawner
//! ```
//!
//! PS: the auto-respawn demonstration in this example is at the end of the `on_meltdown()` function bellow.

use ogre_watchdog::{Config, Hooks, Watchdog};
use std::io::Write;
use std::{sync::Arc, thread, time::Duration};

/// Our configs for the watchdog
const OGRE_WATCHDOG_CONFIG: Config = Config {
    max_unhealthy_executors: 0,
    stall_threshold: Duration::from_secs(1),
    check_interval: Duration::from_millis(1),
    #[cfg(feature = "demotion")]
    demote_stalled_threads: true,
};

/// Our dead-letter manager
struct DeadLetterManager {
    pub dead_letter_events: Vec<u64>, // note: searching through a `Vec` is more efficient than using a `HashSet` for up to a few dozen elements
}
impl DeadLetterManager {
    /// the list file
    const DEAD_LETTER_PATH: &'static str = "/tmp/portable_respawner.deadletter";

    pub fn new() -> Result<Arc<Self>, std::io::Error> {
        Ok(Arc::new(Self {
            dead_letter_events: Self::load_list()?,
        }))
    }

    /// Returns `true` if the given `event_payload` is in the dead-letter list
    pub fn is_dead_listed(&self, event_payload: u64) -> bool {
        self.dead_letter_events.contains(&event_payload)
    }

    /// Appends a list of dead-letter events to any previous list
    pub fn append_to_persistent_list<'a>(
        additional_list: impl Iterator<Item = &'a u64>,
    ) -> Result<(), std::io::Error> {
        let serialized_additional_list = additional_list
            .map(ToString::to_string)
            .collect::<Vec<String>>()
            .join(",");
        // append, flushing immediately
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(Self::DEAD_LETTER_PATH)?;
        file.write_all(serialized_additional_list.as_bytes())?;
        file.flush()?;
        Ok(())
    }

    fn load_list() -> Result<Vec<u64>, std::io::Error> {
        let serialized_list = std::fs::read_to_string(Self::DEAD_LETTER_PATH).or_else(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                Ok(String::new())
            } else {
                Err(e)
            }
        })?;
        let list = serialized_list
            .split(',')
            .filter_map(|s| s.trim().parse::<u64>().ok())
            .collect();
        Ok(list)
    }
}

/// `ogre-watchdog` hooks
#[derive(Clone, Copy)]
struct DemoHooks;
impl Hooks<ExecutorIdType, EventType> for DemoHooks {
    fn on_meltdown(&self, stalled: &[(ExecutorIdType, EventType)]) {
        let stalled_payloads = stalled
            .iter()
            .map(|(_executor_id, event_payload)| event_payload)
            .collect::<Vec<_>>();
        eprintln!(
            "## `ogre_watchdog` kicked in after failing to process events {stalled_payloads:?}"
        );
        let result = DeadLetterManager::append_to_persistent_list(stalled_payloads.into_iter());
        if let Err(err) = result {
            eprintln!("## Error appending to the dead-letter list file after a `ogre_watchdog` meltdown: {err}");
        }

        // re-spawn the process (POSIX & Windows versions)
        //////////////////////////////////////////////////
        use std::process::Command;

        #[cfg(target_os = "linux")]
        {
            // respawn the process in-place
            // (fully cleans-up and starts fresh)
            use std::os::unix::process::CommandExt;
            // Re-exec the same binary with the same args (skip arg0)
            let error = Command::new("/proc/self/exe")
                .args(std::env::args_os().skip(1))
                .exec();

            // on success, the above call never returns
            eprintln!("`ogre_watchdog`: Couldn't respawn the process in-place -- exiting instead: {error}");
            std::process::exit(1);
        }

        #[cfg(target_os = "windows")]
        {
            // windows does not have a execve / execvp equivalent OS call,
            // so we revert back to spawning a new process and exiting this one
            let exe = std::env::current_exe()
                .expect("`ogre_watchdog`: Couldn't respawn the process in-place -- exiting instead: Couldn't get current executable path");
            let args: Vec<_> = std::env::args().skip(1).collect();

            Command::new(exe)
                .args(&args)
                .spawn()
                .expect("`ogre_watchdog`: Couldn't respawn the process in-place -- exiting instead");

            // spawning succeeded -- exit this process gracefully as the new one will continue the work
            std::process::exit(0);
        }
    }
}

/// Our service executor id type
type ExecutorIdType = u64;
/// Our service event payload type
type EventType = u64;

fn main() {

    // start the watchdog
    /////////////////////

    let ogre_watchdog = Watchdog::<ExecutorIdType, EventType>::new(OGRE_WATCHDOG_CONFIG)
        .with_hooks(DemoHooks)
        .start();

    // load dead-letter list
    ////////////////////////

    let dead_letter_manager = DeadLetterManager::new().expect("Can't load the dead-letter list");

    // start the event processors
    /////////////////////////////

    // simulates a single executor: process 10 elements, stalling at element with payload = 6
    for payload in 0..10 {
        if dead_letter_manager.is_dead_listed(payload) {
            println!("!!! not processing dead-listed event {payload}");
            continue;
        }
        println!("... processing event payload {payload}");
        if ogre_watchdog.on_work_start(&0, &payload).is_err() {
            break;
        }
        if payload == 6 {
            // stall
            loop {
                thread::sleep(Duration::from_secs(60));
            }
        }
        ogre_watchdog.on_work_finish(&0);
        thread::sleep(Duration::from_millis(200));
    }

    // after the executor(s) finish, the scheduled job ends gracefully
}
