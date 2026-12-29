ARG BASE_IMAGE=python:3.12-slim-bookworm@sha256:e697c81897302a4c4333bade000d98038fbb21eb064f8ee1fd42d02ebcd9d337
ARG BUILD_IMAGE=protocol-target-lab/lldp-build:1.0.23

FROM ${BUILD_IMAGE} AS build
WORKDIR /src
COPY protocols/lldp/lldp_agent/image/third-party/lldpd/lldpd-1.0.23.tar.gz ./lldpd-1.0.23.tar.gz
RUN echo 'e30284aa015d518345b67e7d1eae3aa22de7bad10550e760010a104fd77675aa  lldpd-1.0.23.tar.gz' | sha256sum -c - \
    && python3 -c "import tarfile; tarfile.open('lldpd-1.0.23.tar.gz').extractall(filter='data')" \
    && cd lldpd-1.0.23 \
    && ./configure \
        --prefix=/usr/local \
        --sysconfdir=/run/protocol-target-lab/etc \
        --localstatedir=/run/protocol-target-lab \
        --with-lldpd-ctl-socket=/run/protocol-target-lab/lldpd.socket \
        --with-lldpd-pid-file=/run/protocol-target-lab/lldpd.pid \
        --disable-shared \
        --enable-static \
        --disable-privsep \
        --with-embedded-libevent \
        --without-snmp \
        --without-xml \
        --without-seccomp \
        --without-readline \
        --without-libbsd \
        --disable-cdp \
        --disable-fdp \
        --disable-edp \
        --disable-sonmp \
        --disable-oldies \
        --disable-doxygen-doc \
    && make -j"$(nproc)" \
    && make DESTDIR=/out install \
    && install -D -m 0755 /out/usr/local/sbin/lldpd /dist/lldpd \
    && install -D -m 0755 /out/usr/local/sbin/lldpcli /dist/lldpcli

FROM ${BASE_IMAGE}
LABEL org.opencontainers.image.title="protocol-target-lab-lldp" \
      org.opencontainers.image.version="0.1.0" \
      io.protocol-target-lab.lldp-response-schema="1" \
      io.protocol-target-lab.lldp-client-schema="1" \
      io.protocol-target-lab.lldp-observer-schema="1" \
      io.protocol-target-lab.lldpd-version="1.0.23" \
      org.opencontainers.image.licenses="MIT AND ISC AND BSD-3-Clause"
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1
WORKDIR /opt/protocol-target-lab
COPY --from=build /dist/lldpd /usr/local/sbin/lldpd
COPY --from=build /dist/lldpcli /usr/local/sbin/lldpcli
COPY protocols/lldp/lldp_agent/worker/server.py \
     protocols/lldp/lldp_agent/worker/client.py \
     protocols/lldp/lldp_agent/worker/lldp_wire.py \
     ./
COPY protocols/lldp/lldp_agent/image/third-party/lldpd/ /usr/share/doc/protocol-target-lab-lldp/lldpd/
COPY protocols/lldp/lldp_agent/image/Dockerfile \
     protocols/lldp/lldp_agent/image/build.Dockerfile \
     protocols/lldp/lldp_agent/image/base-image.lock \
     protocols/lldp/lldp_agent/image/dependencies.lock.json \
     /usr/share/doc/protocol-target-lab-lldp/build/
COPY LICENSE /usr/share/doc/protocol-target-lab-lldp/LICENSE-wrapper
ENTRYPOINT ["python3", "-u", "/opt/protocol-target-lab/server.py"]
