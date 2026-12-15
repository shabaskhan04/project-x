# Stage 03 scheduling

Use jarvis_storage::time::timezone with a configured IANA name. Invalid or absent names fall through to the Android property and then UTC. Jiff uses bundled rules for offline operation independent of phone zoneinfo files. Its system timezone discovery and filesystem data sources are disabled. Refresh the pinned database when timezone rules change.

Call time::parse with a Clock and timezone. Plan.due is Unix seconds. Pass a one-shot to Store::reminder or persist Plan.cron, the resolved IANA name and due via Store::schedule. Only use non-secret reminder text approved for delivery. The dispatcher does no vault lookup or model processing.

- Relative seconds through weeks use elapsed units of fixed length. Today, tomorrow, named weekdays and next weekdays use local dates. Dates default to 09:00. Bare times roll forward if passed. Explicit past times today are invalid.
- Daily, every weekday, every named weekday and first of the month repeat. Times accept noon, midnight, hours, HH:MM and AM/PM.
- time::next_run accepts five numeric fields with lists, ranges, stars and steps. Sunday is 0 or 7. Restricted month-day and weekday fields use OR. The result strictly follows the reference instant. Search is bounded to eight years. Spring gaps skip recurring minutes and invalidate explicit one-shots. Fall folds use the first instant.
- Run one Store::run_scheduler dispatcher. It checks the wall clock after sleeps of at most 30 seconds. It replays up to 16 occurrences per iteration in due order and marks pre-start occurrences missed. Unusable persisted cron or timezone rules disable that schedule. Each occurrence advances in the same SQLite transaction that creates its channel rows.
- Implement scheduler::Delivery with bounded calls and durable key deduplication. Notifications always queue, Telegram queues when online and TTS is opt-in. Up to 48 rows are processed per iteration. Failures retry after 5 seconds, doubling to one hour. A crash after send and before acknowledgement can repeat the call. Exactly-once external effects depend on the sink honoring the key.
