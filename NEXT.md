1. Fixed-slot backend (performance)
  * Provide a fixed_slots backend with a const-generic capacity (e.g., MAX_EXECUTORS).
  * Replace `DashMap` with a preallocated array of slots (MaybeUninit<Entry<T>>) and a bitmap for occupancy.
  * In `debug_assertions`, bounds-check and validate IDs; in release, use unchecked indexing for speed.
  * Expose `executor_id: usize` and omit `ExecutorIdType` to remove hashing altogether.
  * Enforce that callers must give unique, sequenced (starting in 0) `executor_id`s. Possibly using `executor_id.fetch_add(1, Relaxed)`.