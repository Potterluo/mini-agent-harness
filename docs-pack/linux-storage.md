# Linux Storage & NFS Performance Reference (Offline Context7)

## Mount & Permission Diagnosis
- Show mounts & options: `mount | grep -E 'nfs|fuse|lustre|gpfs|ext4|xfs'`
- Check free space & inodes: `df -hT` and `df -i`
- Check open files / locks: `lsof +D <dir>`

## NFS Performance Tuning
- Recommended mount options for high-throughput LLM/KV cache workloads:
  `vers=3,rsize=1048576,wsize=1048576,nconnect=16,hard,timeo=600,retrans=2`
- Symptoms of missing `nconnect`: high latency (>50ms) with throughput capped around 100-200 MB/s on a 10GbE/25GbE link.

## Vdbench / Direct IO Diagnosis
- `openflags=o_direct` bypasses Linux Page Cache to measure real backend storage bandwidth.
- High latency + low MB/s: backend congestion, network drops, or single TCP connection bottleneck.
- Low latency (<5ms) + low MB/s: client `threads` or `xfersize` too small; increase threads (32 -> 128) or block size (64k -> 256k/1m).
