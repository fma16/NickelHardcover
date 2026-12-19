FROM ghcr.io/pgaskin/nickeltc:1.0-9779f94.19

ENV RUSTUP_HOME=/usr/local/rustup \
    CARGO_HOME=/usr/local/cargo \
    PATH=/usr/local/cargo/bin:$PATH

# mise is downloaded as its static release binary: building it from source
# (cargo binstall's fallback) needs a newer CMake than this Debian 10 image has.
ARG MISE_VERSION=v2026.12.13
ARG MISE_SHA256=c1a69e60a850dd2b35cf6ab781e450a469e91c3276360481df8b49286953cf62

RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --no-modify-path --profile minimal --target arm-unknown-linux-gnueabihf && \
    curl --proto '=https' --tlsv1.2 -sSfL -o $CARGO_HOME/bin/mise \
      https://github.com/jdx/mise/releases/download/$MISE_VERSION/mise-$MISE_VERSION-linux-x64-musl && \
    echo "$MISE_SHA256  $CARGO_HOME/bin/mise" | sha256sum -c - && \
    chmod +x $CARGO_HOME/bin/mise && \
    cargo install cargo-binstall && \
    cargo binstall -y resvg && \
    mkdir /.local /.cache && \
    chmod -R a+w $RUSTUP_HOME $CARGO_HOME /.local /.cache
