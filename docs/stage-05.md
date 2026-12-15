# Stage 05 brain

Use one `jarvis_brain::Brain` per trusted session. Supply a Store, Model, Clock, Embedder and IANA time zone. Pass verified channel and authorization metadata in Context. Only direct commands go to handle. Set transcript for untrusted voice input to request clarification. Never submit a retrieved block, model answer or tool result as a command. Only send Reply::Vault to a channel authorized by the reveal policy, with the required deletion controls. Message logs store redacted bodies. Four small-talk or transformation turns are retained in memory.

## Command grammar

- Use `my birthday is YYYY-MM-DD`, `my name is …`, `I live in …`, `what is my birthday?`, `where do I live?`, `what do you know` and `forget my birthday`. The assisted forms are `I was born on …`, `I am called …` and `I reside in …`. Candidates must match the source and expected fields. Exact personal queries stop on a miss.
- Use `remember TEXT`, `forget TEXT`, `search QUERY`, `recall QUERY` and `emergency QUERY`. The existing retrieval configuration sets thresholds and emergency keywords. Reader answers require a trailing [id] citation and lexical support in that block. Unsupported answers quote the best hit. This checks token presence, not semantic entailment.
- Local vault commands are `vault put LABEL = VALUE`, `vault list`, `vault get LABEL` and `vault delete LABEL`. Outer command whitespace is trimmed. Get also honors Stage 02 channel permissions. Keep secrets out of ordinary notes. The byte guard compares against currently stored values and cannot recognize arbitrary unlabelled new secrets.
- Use `remind in 10 minutes | water`, `schedule every weekday at 9 | walk`, `timer 5 minutes`, `alarm 6pm`, `list reminders`, `list schedules`, `cancel reminder ID` and `cancel schedule ID`. Lists show up to 20 rows. Time syntax follows Stage 03.
- Other commands include `calculate 8 / 2` (checked integer arithmetic with exact division), `status`, `jobs`, `nodes`, `help`, `cloud on` and `cloud off`. Device, pairing and admin controls are unavailable.
- The router can select alternate writes matching `save note TEXT`, `notify me WHEN to TEXT` or `repeat WHEN to TEXT`. Two invalid attempts allow safe conversation or clarification without queuing. Valid offline abstentions queue local cloud_qa jobs. No job dispatch here.
- Cloud synthesis requires local opt-in plus online and synthesis flags. The mocked cloud reader masks tokens containing uppercase letters, numbers or common identifier punctuation and configured names. This heuristic needs privacy review before connecting any live provider.

## Model fixtures

Supply a scripted Mock or wrap a future adapter through Model. System instructions and JSON data are separate. Use Tape::Record(Vec::new()) with synthetic data and freeze() to get ordered task/response JSON without requests. Tape::replay consumes that JSON without calling the adapter. Review fixture privacy before saving. Recording stops at 128 responses. The first 24 token log probabilities determine chat confidence.

Run `cargo run --quiet -p jarvis-brain --example grammar > prompts/router.gbnf` after schema edits. Unit tests check byte equality. The strings catalogue uses one simple quoted literal per line. Serde derives provide strict tool and extractor decoding. JSON and Jiff reuse workspace dependencies for data boundaries and time zones. No new third-party packages enter the lockfile.
