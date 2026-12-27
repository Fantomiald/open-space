# The two containers of native/package/ci/linux.sh.
FROM node:24-bookworm AS node

# build: what a developer's Linux has, to check, test and package
FROM rust:1.100.1-bookworm AS build
RUN apt-get update && apt-get install -y --no-install-recommends libgtk-3-dev libwebkit2gtk-4.1-dev
COPY --from=node /usr/local /usr/local/node
ENV PATH=/usr/local/node/bin:$PATH
RUN rustup component add clippy rustfmt \
  && useradd --create-home snowkite && mkdir /work && chown snowkite /work \
  && chmod -R a+w /usr/local/cargo

# bare: a screen and nothing of what builds, so that the package has to bring what it needs
FROM debian:bookworm-slim AS bare
RUN apt-get update && apt-get install -y --no-install-recommends xvfb xauth openbox xdotool x11-utils imagemagick mesa-vulkan-drivers git procps \
  && useradd --create-home snowkite
# for the scripts of the checks and the stand-in agent, out of the PATH: the app is given no Node
COPY --from=node /usr/local/bin/node /opt/tools/node
