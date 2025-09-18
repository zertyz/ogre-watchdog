//! A step forward a simple "hello world", demonstrating the meltdown process.
//! 1) Sets up a simulated long runner with 3 consumers
//! 2) Two of them will fail
//! 3) The `ogre-watchdog` is configured to only meltdown when 2 consumers (or more)
//!    are compromised

use ogre_watchdog::{Config, Hooks, Watchdog};
use std::io::{stdout, Write};
use std::{sync::Arc, thread, time::Duration};

/// Our configs for the watchdog
const OGRE_WATCHDOG_CONFIG: Config = Config {
    // 3 executors total; meltdown when max_unhealthy_executors > 1 (i.e., at least 2 stalled)
    max_unhealthy_executors: 1,
    stall_threshold: Duration::from_secs(1),
    check_interval: Duration::from_millis(1),
    #[cfg(feature = "demotion")]
    demote_stalled_threads: true,
};

/// Should the watchdog kick in, the program will exit with this status
const OGRE_WATCHDOG_EXIT_CODE: i32 = 17;

/// `ogre-watchdog` hooks
#[derive(Clone, Copy)]
struct DemoHooks;
impl Hooks<ExecutorIdType, EventType> for DemoHooks {
    fn on_stalled(&self, key: &ExecutorIdType, payload: &EventType) {
        println!("executor {key} stalled while processing {payload}");
        flush();
    }

    fn on_recovered(&self, key: &ExecutorIdType, payload: &EventType) {
        println!("executor {key} recovered and completed {payload}");
        flush();
    }

    fn on_meltdown(&self, stalled: &[(ExecutorIdType, EventType)]) {
        println!("kickstarting the meltdown process");
        for (executor_id, payload) in stalled {
            println!(
                "  (final-attempt) noting stalled executor {executor_id} when performing {payload}"
            );
        }
        flush();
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

    // start the event processors
    /////////////////////////////

    // executor 0: stays healthy forever (keeps re-submitting fast jobs)
    {
        let ogre_watchdog = Arc::clone(&ogre_watchdog);
        thread::spawn(move || {
            let me: ExecutorIdType = 0;
            let mut payload: EventType = 1001;
            loop {
                if ogre_watchdog.on_work_start(&me, &payload).is_err() {
                    println!(
                        "executor {me}: new works are not being accepted. bailing out at job {payload}"
                    );
                    flush();
                    break;
                }
                ogre_watchdog.on_work_finish(&me);
                thread::sleep(Duration::from_millis(200));
                payload += 1;
            }
        });
    }

    // executor 1: starts a job that takes a little bit more than the threshold,
    //             then recovers and immediately freezes
    {
        let ogre_watchdog = Arc::clone(&ogre_watchdog);
        thread::spawn(move || {
            let me: ExecutorIdType = 1;
            let mut payload: EventType = 2001;
            ogre_watchdog.on_work_start(&me, &payload).unwrap();
            thread::sleep(Duration::from_millis(1010));
            ogre_watchdog.on_work_finish(&me);
            payload += 1;
            ogre_watchdog.on_work_start(&me, &payload).unwrap();
            // stall
            loop {
                thread::sleep(Duration::from_secs(60));
            }
        });
    }

    // executor 2: completes the first 2 jobs just in time, then freezes
    {
        let ogre_watchdog = Arc::clone(&ogre_watchdog);
        thread::spawn(move || {
            let me: ExecutorIdType = 2;
            let mut payload: EventType = 3001;
            for _ in 0..2 {
                ogre_watchdog.on_work_start(&me, &payload).unwrap();
                thread::sleep(Duration::from_millis(990));
                ogre_watchdog.on_work_finish(&me);
                payload += 1;
            }
            ogre_watchdog.on_work_start(&me, &payload).unwrap();
            // stall
            loop {
                thread::sleep(Duration::from_secs(60));
            }
        });
    }

    // simulates a long runner service
    loop {
        thread::sleep(Duration::from_secs(1));
    }
}

fn flush() {
    let _ = stdout().flush();
}
