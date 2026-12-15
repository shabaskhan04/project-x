# Release security

Only run an installer from a trusted, independently authenticated archive. The included checksums detect damage. An attacker replacing the archive can replace the manifest too. Review Cargo.lock, sbom.json and sources.sha256 before release. Retain corresponding source and license notices when distributing native engines.

Keep the release tree and working directory root-owned and private. Never run from shared storage. Disable shell tracing and core dumps. Do not put secrets in command arguments, model URLs, diagnostic output or logs. Keep the gateway and inference ports on loopback. Other apps may reach loopback. Keep unneeded services disabled. Use the local Unix socket for privileged operations.

Treat tool replies, retrieved data, transcripts and downloads as untrusted. Never supply vault values to inference or external services. Keep recovery material offline. If integrity fails, stop the boot loops, quarantine the tree, rotate affected credentials from a trusted machine and restore from a verified backup. A compromised root account can read process memory.
