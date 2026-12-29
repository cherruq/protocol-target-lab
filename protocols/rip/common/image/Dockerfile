ARG BASE_IMAGE=python:3.12-slim-bookworm@sha256:e697c81897302a4c4333bade000d98038fbb21eb064f8ee1fd42d02ebcd9d337
ARG BUILD_IMAGE=protocol-target-lab/rip-build:2.20.1

FROM ${BUILD_IMAGE} AS build
WORKDIR /src
COPY protocols/rip/common/image/third-party/bird/bird-2.20.1.tar.gz ./bird-2.20.1.tar.gz
RUN echo '553dca02a9b324e3787b1d71334896d7f4afe00dad4c758c401a532bb3e86be2  bird-2.20.1.tar.gz' | sha256sum -c - \
    && python3 -c "import tarfile; tarfile.open('bird-2.20.1.tar.gz').extractall(filter='data')" \
    && cd bird-2.20.1 \
    && ./configure \
        --prefix=/usr/local \
        --with-protocols=rip,static \
        --disable-client \
    && make -j"$(nproc)" bird \
    && install -D -m 0755 bird /out/sbin/bird

FROM ${BASE_IMAGE}
LABEL org.opencontainers.image.title="protocol-target-lab-rip" \
      org.opencontainers.image.version="0.1.0" \
      io.protocol-target-lab.rip-response-schema="1" \
      io.protocol-target-lab.rip-client-schema="1" \
      io.protocol-target-lab.rip-observer-schema="1" \
      io.protocol-target-lab.bird-version="2.20.1" \
      org.opencontainers.image.licenses="MIT AND GPL-2.0-or-later"
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1 PYTHONPATH=/opt/protocol-target-lab
WORKDIR /opt/protocol-target-lab
COPY --from=build /out/sbin/bird /usr/local/sbin/bird
COPY protocols/rip/common/lib/*.py ./
COPY protocols/rip/*/worker/*.py ./
COPY protocols/rip/common/image/third-party/bird/ /usr/share/doc/protocol-target-lab-rip/bird/
COPY protocols/rip/common/image/Dockerfile \
     protocols/rip/common/image/build.Dockerfile \
     protocols/rip/common/image/base-image.lock \
     protocols/rip/common/image/dependencies.lock.json \
     /usr/share/doc/protocol-target-lab-rip/build/
COPY LICENSE /usr/share/doc/protocol-target-lab-rip/LICENSE-wrapper
USER 0:0
ENTRYPOINT ["python3", "-u"]
