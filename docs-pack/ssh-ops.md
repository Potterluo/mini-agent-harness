# SSH & sshpass Remote Ops Reference (Offline Context7)

## Key-based SSH
- Non-interactive command: `ssh -o BatchMode=yes -o StrictHostKeyChecking=no -o ConnectTimeout=5 user@host "hostname; df -h"`

## Password-based SSH with sshpass (Air-gapped Clusters)
- Never pass password via `-p` on the command line (visible in `ps`). Use `-e` with `SSHPASS` env var:
  `SSHPASS='<pass>' sshpass -e ssh -o StrictHostKeyChecking=no -o ConnectTimeout=5 user@host "uname -a; free -h"`
- File sync over SSH:
  `SSHPASS='<pass>' sshpass -e rsync -avz -e "ssh -o StrictHostKeyChecking=no" ./file user@host:/tmp/`

## Tmux Persistent Remote Sessions
- Start detached: `tmux new -s ops`
- Reattach: `tmux attach -t ops`
