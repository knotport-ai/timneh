# Build environment for the Linux adapter executables. Debian 12 (glibc 2.36)
# is the oldest baseline the node archives support, so the executables run on
# every Linux the node runs on. The base image is pinned by digest.
FROM debian:bookworm-slim@sha256:734a72b3d6142a71993b4bc580ca01d8ca687f77a2c422d96a961d3376b179bc
ARG TARGETARCH
RUN apt-get update && apt-get install -y --no-install-recommends \
      build-essential pkg-config libssl-dev zlib1g-dev git curl ca-certificates python3 \
    && rm -rf /var/lib/apt/lists/*
RUN set -eu; case "$TARGETARCH" in \
      amd64) rust=x86_64-unknown-linux-gnu; rs=b1c8cb14e30889e7e2999e6b69e62d9e9b9ffc0f4df8180564d306d9680e6c55 ;; \
      arm64) rust=aarch64-unknown-linux-gnu; rs=9f608c142e0e38a78957d0661ba1dfaf0b6fb37184cfaa4b9a0aa57af6184282 ;; \
      *) exit 1 ;; \
    esac; \
    curl --proto '=https' -fsSL "https://static.rust-lang.org/rustup/dist/$rust/rustup-init" -o /tmp/rustup-init; \
    echo "$rs  /tmp/rustup-init" | sha256sum -c -; chmod +x /tmp/rustup-init; \
    CARGO_HOME=/opt/cargo RUSTUP_HOME=/opt/rustup /tmp/rustup-init -y --no-modify-path --profile minimal --default-toolchain 1.93.1; \
    rm /tmp/rustup-init; \
    git config --system --add safe.directory '*'
ENV PATH=/opt/cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
    RUSTUP_HOME=/opt/rustup RUSTUP_TOOLCHAIN=1.93.1
RUN useradd --uid 1100 --home-dir /home/builder --create-home builder
USER builder
