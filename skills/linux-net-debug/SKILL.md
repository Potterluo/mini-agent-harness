---
name: linux-net-debug
description: Offline Linux network & storage mount troubleshooting SOP (proxy hijack, DNS, TCP ports, iptables, NFS/Posix latency).
---

# Linux Network & Storage Troubleshooting Skill

When diagnosing connectivity or mount issues in air-gapped environments:

1. **Proxy & DNS**: Check `HTTP_PROXY`/`HTTPS_PROXY`/`NO_PROXY`; test `dig` / `getent hosts`.
2. **TCP Reachability**: Use `net_probe` tool first, or `nc -zv <host> <port>`, `ss -tulnp`, `ip -s link`.
3. **Packet Capture**: For intermittent drops or resets, use `tcpdump -ni any port <port> -c 50`.
4. **Storage & Mounts**: Check `df -h`, `mount | grep <dir>`, `ls -ld <dir>`, `id`, and test write permissions.
   - For slow NFS: check `nconnect=8/16`, `rsize=1048576`, `wsize=1048576`, `vers=3` or `4.1`.
