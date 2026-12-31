# syntax=docker/dockerfile:1.7
FROM rust:1-bookworm AS builder
WORKDIR /build
COPY Cargo.toml ./
COPY src ./src
COPY skills ./skills
COPY docs-pack ./docs-pack
RUN cargo build --release && ls -lh target/release/mini-harness

FROM debian:bookworm-slim

ENV MINI_HARNESS_SESSIONS_DIR=/data/sessions \
    TZ=Asia/Shanghai

# Common air-gapped ops & troubleshooting toolbox (native amd64 & arm64)
RUN apt-get update && apt-get install -y --no-install-recommends \
      ca-certificates tini openssl \
      openssh-client sshpass telnet \
      curl wget rsync git \
      net-tools iproute2 iputils-ping dnsutils traceroute netcat-openbsd socat nmap tcpdump \
      redis-tools postgresql-client sqlite3 \
      jq zip unzip tar gzip bzip2 xz-utils \
      vim less file procps htop lsof strace psmisc tmux bc diffutils patch \
    && rm -rf /var/lib/apt/lists/* /var/cache/apt/archives/* \
    && mkdir -p /opt/mini-harness/skills /opt/mini-harness/docs /data/sessions /workspace

COPY --from=builder /build/target/release/mini-harness /usr/local/bin/mini-harness
COPY skills/ /opt/mini-harness/skills/
COPY docs-pack/ /opt/mini-harness/docs/

WORKDIR /workspace
VOLUME ["/data", "/workspace"]
EXPOSE 8080

ENTRYPOINT ["/usr/bin/tini", "--", "/usr/local/bin/mini-harness"]
