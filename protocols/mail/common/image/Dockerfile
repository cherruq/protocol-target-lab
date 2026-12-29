ARG BASE_IMAGE=python:3.12-slim-bookworm@sha256:e697c81897302a4c4333bade000d98038fbb21eb064f8ee1fd42d02ebcd9d337
ARG BUILD_IMAGE=protocol-target-lab/mail-build:2.3.21.1

FROM ${BUILD_IMAGE} AS build
WORKDIR /src
COPY protocols/mail/common/image/third-party/dovecot/dovecot-2.3.21.1.tar.gz ./dovecot-2.3.21.1.tar.gz
RUN echo '2d90a178c4297611088bf7daae5492a3bc3d5ab6328c3a032eb425d2c249097e  dovecot-2.3.21.1.tar.gz' | sha256sum -c - \
    && python3 -c "import tarfile; tarfile.open('dovecot-2.3.21.1.tar.gz').extractall(filter='data')" \
    && cd dovecot-2.3.21.1 \
    && ./configure \
        --prefix=/usr/local \
        --sysconfdir=/etc \
        --localstatedir=/var \
        --disable-static \
        --without-pam \
        --without-shadow \
        --without-bsdauth \
        --without-gssapi \
        --without-ldap \
        --without-sql \
        --without-lua \
        --without-solr \
        --without-sodium \
        --without-icu \
        --without-lz4 \
        --without-zstd \
        --without-bzlib \
        --without-libcap \
        --without-systemd \
        --without-textcat \
        --without-stemmer \
        --with-ssl=openssl \
    && make -j"$(nproc)" \
    && make DESTDIR=/out install \
    && rm -rf /out/usr/local/include \
              /out/usr/local/share/aclocal \
              /out/usr/local/share/doc \
              /out/usr/local/share/man \
              /out/etc \
              /out/var \
    && find /out/usr/local/lib -name '*.la' -delete

FROM ${BASE_IMAGE}
LABEL org.opencontainers.image.title="protocol-target-lab-mail" \
      org.opencontainers.image.version="0.1.0" \
      io.protocol-target-lab.mail-response-schema="1" \
      io.protocol-target-lab.mail-client-schema="1" \
      io.protocol-target-lab.dovecot-version="2.3.21.1" \
      io.protocol-target-lab.tls-scenarios="1" \
      org.opencontainers.image.licenses="MIT AND LGPL-2.1-only"
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1 PYTHONPATH=/opt/protocol-target-lab
WORKDIR /opt/protocol-target-lab
RUN groupadd --system dovecot \
    && useradd --system --gid dovecot --home-dir /nonexistent --no-create-home --shell /usr/sbin/nologin dovecot \
    && groupadd --system dovenull \
    && useradd --system --gid dovenull --home-dir /nonexistent --no-create-home --shell /usr/sbin/nologin dovenull \
    && groupadd --gid 5000 vmail \
    && useradd --uid 5000 --gid 5000 --home-dir /tmp/plab-mail --no-create-home --shell /usr/sbin/nologin vmail
COPY --from=build /out/usr/local/ /usr/local/
RUN ldconfig \
    && for bin in /usr/local/sbin/dovecot \
                  /usr/local/libexec/dovecot/pop3-login \
                  /usr/local/libexec/dovecot/imap-login \
                  /usr/local/libexec/dovecot/pop3 \
                  /usr/local/libexec/dovecot/imap \
                  /usr/local/libexec/dovecot/auth \
                  /usr/local/libexec/dovecot/config; do \
        ldd "$bin" | grep -q 'not found' && exit 1 || true; \
    done
COPY protocols/mail/common/lib/*.py ./
COPY protocols/mail/*/worker/*.py ./
COPY shared/tls/lab.crt shared/tls/lab.key ./tls/
RUN chmod 0644 ./tls/lab.crt && chmod 0600 ./tls/lab.key
COPY protocols/mail/common/image/third-party/dovecot/ /usr/share/doc/protocol-target-lab-mail/dovecot/
COPY protocols/mail/common/image/Dockerfile \
     protocols/mail/common/image/build.Dockerfile \
     protocols/mail/common/image/base-image.lock \
     protocols/mail/common/image/dependencies.lock.json \
     /usr/share/doc/protocol-target-lab-mail/build/
COPY LICENSE /usr/share/doc/protocol-target-lab-mail/LICENSE-wrapper
USER 0:0
ENTRYPOINT ["python3", "-u"]
