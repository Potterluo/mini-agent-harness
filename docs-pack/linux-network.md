# Linux Network Troubleshooting Reference (Offline Context7)

## Proxy & DNS Checks
- Inspect proxy vars: `env | grep -i proxy`
- Bypass proxy with curl: `curl -v --noproxy '*' http://<ip>:<port>/v1/models`
- DNS resolution: `dig +short <host>` or `getent hosts <host>`

## Port & Socket Inspection
- TCP connect test: `nc -zv -w 3 <ip> <port>`
- Listening sockets & owning PIDs: `ss -tulnp`
- Active TCP states & retransmits: `ss -tin dst <ip>`
- Interface drops/errors: `ip -s link show`

## Packet Capture & Routing
- Capture HTTP/API traffic on port 8000: `tcpdump -ni any port 8000 -c 50`
- Trace path: `traceroute -n <ip>`
- Firewall (RHEL/openEuler/Kylin): `firewall-cmd --list-ports` / `firewall-cmd --add-port=8080/tcp --permanent && firewall-cmd --reload`
