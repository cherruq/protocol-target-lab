ARG BASE_IMAGE=python:3.12-slim-bookworm@sha256:e697c81897302a4c4333bade000d98038fbb21eb064f8ee1fd42d02ebcd9d337
ARG BUILD_IMAGE=protocol-target-lab/ntp-build:4.9

FROM ${BUILD_IMAGE} AS build
WORKDIR /src
COPY protocols/ntp/common/image/third-party/chrony/chrony-4.9.tar.gz ./chrony-4.9.tar.gz
RUN echo '4924c6f530105bcd5b9e9e33c48a2ae1bfd889222c8480bc41601110efc864d0  chrony-4.9.tar.gz' | sha256sum -c - \
    && python3 -c "import tarfile; tarfile.open('chrony-4.9.tar.gz').extractall(filter='data')" \
    && cd chrony-4.9 \
    && ./configure \
        --prefix=/usr/local \
        --disable-readline \
        --without-editline \
        --disable-sechash \
        --without-nettle \
        --without-gnutls \
        --without-nss \
        --without-tomcrypt \
        --disable-nts \
        --disable-cmdmon \
        --disable-refclock \
        --disable-phc \
        --disable-pps \
        --disable-ipv6 \
        --disable-rtc \
        --disable-privdrop \
        --without-libcap \
        --without-seccomp \
        --disable-timestamping \
        --with-user=root \
    && make -j"$(nproc)" chronyd \
    && install -D -m 0755 chronyd /out/chronyd

FROM ${BASE_IMAGE} AS dependencies
COPY protocols/ntp/common/image/third-party/ntplib/ntplib-0.4.0-py2.py3-none-any.whl /deps/
COPY protocols/ntp/common/image/requirements.lock /deps/requirements.lock
RUN python3 -m pip install --no-cache-dir --no-index --no-deps --require-hashes --find-links=/deps --target=/opt/deps -r /deps/requirements.lock

FROM ${BASE_IMAGE}
LABEL org.opencontainers.image.title="protocol-target-lab-ntp" \
      org.opencontainers.image.version="0.1.0" \
      io.protocol-target-lab.ntp-response-schema="1" \
      io.protocol-target-lab.ntp-client-schema="1" \
      io.protocol-target-lab.chrony-version="4.9" \
      io.protocol-target-lab.ntplib-version="0.4.0" \
      org.opencontainers.image.licenses="MIT AND GPL-2.0-only"
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1 PYTHONPATH=/opt/deps:/opt/protocol-target-lab
WORKDIR /opt/protocol-target-lab
COPY --from=build /out/chronyd /usr/local/sbin/chronyd
COPY --from=dependencies /opt/deps/ /opt/deps/
COPY protocols/ntp/common/lib/*.py ./
COPY protocols/ntp/*/worker/*.py ./
COPY protocols/ntp/common/image/third-party/ /usr/share/doc/protocol-target-lab-ntp/third-party/
COPY protocols/ntp/common/image/Dockerfile \
     protocols/ntp/common/image/build.Dockerfile \
     protocols/ntp/common/image/base-image.lock \
     protocols/ntp/common/image/dependencies.lock.json \
     protocols/ntp/common/image/requirements.lock \
     /usr/share/doc/protocol-target-lab-ntp/build/
COPY LICENSE /usr/share/doc/protocol-target-lab-ntp/LICENSE-wrapper
USER 65532:65532
ENTRYPOINT ["python3", "-u"]
