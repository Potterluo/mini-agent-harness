# Docker & Container Ops Reference (Offline Context7)

## Networking
- Host service from Linux container: add `--add-host=host.docker.internal:host-gateway` and connect to `http://host.docker.internal:<port>`.
- Full host network stack (for `ss`, `tcpdump`, `ip`, `nmap`, local services): `docker run --network host ...`.
- Bypass broken corporate proxies inside container: `-e HTTP_PROXY= -e HTTPS_PROXY= -e NO_PROXY='*'`.

## Volume Mounts & Permissions
- Read-only mount: `-v /host/dir:/container/dir:ro`.
- Permission denied on mounted output dir: check container `id` (e.g. uid 999 or 1000) and fix on host with `chown -R <uid>:<gid> /host/outputs`.
- Inspect mounts of another running container: `docker inspect --format '{{json .Mounts}}' <name> | jq .`.

## Offline Image Transfer
- Save: `docker save <image> | gzip -1 > image.tar.gz`
- Load: `docker load -i image.tar.gz`
- Multi-arch inspect: `docker buildx imagetools inspect <image>`
