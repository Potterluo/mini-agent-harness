---
name: ssh-remote-ops
description: Safe remote server inspection using ssh / sshpass in air-gapped customer clusters.
---

# Remote SSH Ops Skill

1. Prefer `ssh_exec` tool (supports key auth or `sshpass` via `SSH_PASS` env var without leaking passwords in process args).
2. Always start with read-only inspection commands (`hostname; uname -a; df -h; free -h; ss -tulnp; docker ps`).
3. Never run destructive commands (`rm -rf`, `mkfs`, `reboot`) without explicit user confirmation.
4. For multi-node checks, run identical read-only probes across nodes and summarize differences in a table.
