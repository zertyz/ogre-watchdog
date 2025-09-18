//! Demonstrates how to implement a dead-letter list and
//! how to exclude events that causes batch processors / scheduled jobs to degrade
//! or fail on previous runs.
//!
//! This pattern requires a starter supervisor, restarting the program if a particular
//! exit code is given.
//!
//! For the purposes of this test, the following script can be used to simulate the supervisor:
//! ```nocompile
//! rm /tmp/deadletter.ogre_watchdog; while true; do ./target/debug/examples/scheduled_job_deadletter; if [ $? -eq 17 ]; then echo "SUPERVISOR: restarting the job"; else echo "SUPERVISOR: job ended gracefully"; break; fi; done
//! ```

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
    const DEAD_LETTER_PATH: &'static str = "/tmp/deadletter.ogre_watchdog";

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

/// Should the watchdog kick in, the program will exit with this status
const OGRE_WATCHDOG_EXIT_CODE: i32 = 17;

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
        std::process::exit(OGRE_WATCHDOG_EXIT_CODE);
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
