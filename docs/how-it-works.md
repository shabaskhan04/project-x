# How Jarvis-Core works

The phone is the primary computer. A long-running program called the gateway accepts requests and checks what each caller may do. The brain applies rules to the request. SQLite holds the records, so a saved fact can be read even when the network and model services are unavailable.

## What connects to what

Solid lines show the basic local setup. Dotted lines show separately configured paths. Arrows follow the request or data transfer. Replies generally return through the same channel.

```mermaid
flowchart TD
  CLI[Owner CLI] -->|jarvis.sock| G[Gateway on phone A]
  Client[HTTP client] -->|Loopback port 8765| G
  LAN[Private LAN client] -.->|Restricted HTTP| G
  Bot[Telegram text or voice] -.->|Owner checks| G
  Mic[Button and microphone] -.-> STT[Local transcription] -.-> G
  MCP[MCP client] -.->|stdio bridge or HTTP| G
  G --> State[(gateway.db / access and retries)]
  G --> Brain[Rules and retrieval]
  Brain --> DB[(jarvis.db / records, vault and jobs)]
  G -.-> Android[Android actions]
  G -.-> Tools[Approved external MCP tools]
  G -.-> Speech[Local speech output]
  DB -.->|Eligible jobs| Worker[Cloud worker]
  Worker -.-> Provider[Configured provider]
  Worker -.->|Discovery and approved reads| Tools
  Laptop[Laptop import bundle] -.-> Import[Storage importer] -.-> DB
  DB -.-> Sync[Sync and snapshot CLI]
  Sync -.-> Remote[Supabase]
  Remote -.-> Dash[Owner dashboard]
  Remote -.-> Restore[Restore CLI] -.-> Fresh[(Fresh database)]
```

The dashboard reads device, heartbeat and snapshot metadata. Its extra reports and mailbox need a separate producer. The backup worker cannot answer dashboard commands. See [dashboard setup](stage-13.md).

## How a question gets an answer

```mermaid
flowchart TD
  Ask[Incoming request] --> Check{Channel permitted?}
  Check -->|No| Stop[Deny]
  Check -->|Yes| Kind{Request type}
  Kind -->|Exact fact| Find{Exact match?}
  Find -->|Yes| Copy[Return stored fact]
  Find -->|No| Missing[Report missing]
  Kind -->|Vault| Access{Authorized reveal path?}
  Access -->|No| Stop
  Access -->|Yes| Label{Exact label?}
  Label -->|No| Missing
  Label -->|Yes| Reveal[Copy value directly to protected output]
  Kind -->|General question| Local{Local answer available?}
  Local -->|Yes| Reply[Return answer]
  Local -->|No| Job[Queue eligible question]
  Job --> Policy{Cloud enabled and policy allows?}
  Policy -->|No| Offline[No provider request]
  Policy -->|Yes| Send[Send screened question without history]
```

For example, a Telegram vault request can grant a short window to retrieve the value locally. The bot never sends the value. Ordinary chat rejects vault replies. See [gateway authentication](stage-06.md) and [cloud policy](stage-08.md).

## Where models run

```mermaid
flowchart LR
  Watch[Magisk watchdog] --> Supervisor[jarvisd]
  Supervisor -->|Starts and monitors| Local[Local model services]
  Caller[Configured inference client] --> Local
  Caller -.->|Paired cluster transport| Peer[Node B model services]
```

The standard gateway uses offline chat and embedding implementations. Starting the supervisor alone does not connect those models to chat. Node B is optional. Records, scheduling and Telegram stay on A. See [service supervision](stage-04.md) and [pairing](stage-11.md).

## How recovery works

```mermaid
flowchart LR
  DB[(Primary database)] --> Seal[Encrypt snapshot and changes]
  Seal --> Store[Supabase]
  Store --> Key[Open with recovery key]
  Key --> Verify[Replay and verify in fresh database]
  Verify -->|Pass| Review[Inspect before switching]
  Verify -->|Fail| Keep[Keep original database]
```

Keep the recovery key offline. The optional plaintext search mirror is separate from encrypted recovery. Local snapshots may contain vault data. Protect them and follow the [recovery guide](stage-12.md) before testing a restore.
