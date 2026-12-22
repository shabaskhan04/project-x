# Cortex troubleshooting

## Cortex does not answer on Device A

1. Check the address in `CORTEX_PEER_ADDR` (LAN IP, Tailscale IP, or manual
   private IP) and port (default 9844). Tailscale Funnel is not supported by
   design.
2. Run `cortexd nodes test <addr>` on the primary. A TLS or identity error means
   pairing is missing or revoked: re-pair from both sides.
3. Run `cortexd health --db ... --graph ...` on Device B locally. If it fails,
   read `/data/adb/jarvis-cortex/state/cortex.log`.
4. Device A must keep working without Device B. If chat stops when Cortex is
   off, that is a gateway wiring bug, not a Cortex failure — report it.

## `busy` or `unavailable` responses

- `busy.resource` means the host profile is LOW_MEMORY/EMERGENCY or the single
  heavy slot is taken. Wait, charge the phone, or cool it down. Do not disable
  Android thermal limits.
- `unavailable.provider` / `provider.unavailable` means no model or embedding
  adapter is configured in `cortexd`. Use `cortexd query` and workflows that do
  not need a model, or run the runtime through a gateway host.

## Sync does not advance

- Verify Device B can open `graph.db` and `cortex.db` and the directories are
  writable by the service user (mode 700 dirs, 600 files).
- Run `cortexd sync ... --rebuild` from the primary to rebuild derived state
  from canonical records. Canonical data on Device A is never modified.
- Check that `cortex_changes` is growing on Device A (`select count(*) from
  cortex_changes`). If a record had a vault value it is intentionally a
  redacted tombstone, not a failure.

## Stale or wrong fact in the graph

- Present queries must prefer the canonical corrected fact via
  `graph_superseded_sources`. Force a rebuild with `cortexd sync --rebuild`
  (`graph.clear` then replay).
- If the owner deleted a memory, confirm Device A emitted a tombstone and sync
  ran after the deletion.

## Workflow stuck in `paused` or `running`

- `paused` is normal for wait/approval checkpoints. Use
  `cortexd workflow resume <id> --approve` (or `--reject`).
- After a crash, a run that was `running` becomes `paused`; resume continues
  from the saved cursor. Completed steps are not repeated.
- A run in `failed` must be inspected; fix the input/host and start a new run.

## Agent refuses a tool

Expected for tools outside the agent allowlist, shell-like operations, vault
tools, or external writes without approval. A second identical call in a row is
blocked to stop loops. Check `cortexd agents` for the allowed tools per agent.

## Pairing or identity problems

Certificates live next to the process working directory (`node.der`,
`key.der`, `peer.der`) using the existing Stage 11 layout. Files must be mode
600. A revoked peer is rejected even with a valid certificate.

## Ports and firewalls

Allow port 9844 only on the private interface (Wi-Fi LAN or Tailscale). Do not
port-forward it on a router. Android battery optimization may kill the service:
use the existing Magisk service.d approach and keep the boot script.

## Upgrade complaints about schema version

`jarvis.db` is at `user_version = 16` after migration 016. An older binary
refuses to run on a newer schema; restore the previous binary together with its
matching backup as described in UPGRADE_ROLLBACK.md.
