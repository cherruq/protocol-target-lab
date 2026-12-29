ARG BASE_IMAGE=python:3.12-slim-bookworm@sha256:e697c81897302a4c4333bade000d98038fbb21eb064f8ee1fd42d02ebcd9d337
FROM ${BASE_IMAGE} AS dependencies
COPY protocols/ftp/ftp_server/image/third-party/setuptools-84.2.1-py3-none-any.whl \
     protocols/ftp/ftp_server/image/third-party/pyasyncore-1.0.5-py3-none-any.whl \
     protocols/ftp/ftp_server/image/third-party/pyasynchat-1.0.5-py3-none-any.whl \
     protocols/ftp/ftp_server/image/third-party/pyftpdlib-2.2.0.tar.gz \
     /deps/
COPY protocols/ftp/ftp_server/image/build-requirements.lock /deps/build-requirements.lock
COPY protocols/ftp/ftp_server/image/requirements.lock /deps/requirements.lock
RUN python3 -m pip install --no-cache-dir --no-index --no-deps --require-hashes --find-links=/deps -r /deps/build-requirements.lock && \
    python3 -m pip install --no-cache-dir --no-build-isolation --no-index --no-deps --require-hashes --find-links=/deps --target=/opt/deps -r /deps/requirements.lock

FROM ${BASE_IMAGE}
LABEL org.opencontainers.image.title="protocol-target-lab-ftp"
LABEL org.opencontainers.image.version="0.1.0"
LABEL io.protocol-target-lab.ftp-response-schema="1" \
      io.protocol-target-lab.ftp-client-schema="1" \
      io.protocol-target-lab.pyftpdlib-version="2.2.0" \
      org.opencontainers.image.licenses="MIT AND Python-2.0"
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1 PYTHONPATH=/opt/deps
WORKDIR /opt/protocol-target-lab
COPY --from=dependencies /opt/deps/ /opt/deps/
COPY protocols/ftp/ftp_server/worker/ftp_config.py \
     protocols/ftp/ftp_server/worker/server.py \
     protocols/ftp/ftp_server/worker/client.py \
     ./
COPY protocols/ftp/ftp_server/image/third-party/ /usr/share/doc/protocol-target-lab-ftp/dependencies/
COPY protocols/ftp/ftp_server/image/Dockerfile \
     protocols/ftp/ftp_server/image/base-image.lock \
     protocols/ftp/ftp_server/image/dependencies.lock.json \
     protocols/ftp/ftp_server/image/build-requirements.lock \
     protocols/ftp/ftp_server/image/requirements.lock \
     /usr/share/doc/protocol-target-lab-ftp/build/
COPY LICENSE /usr/share/doc/protocol-target-lab-ftp/LICENSE-wrapper
USER 65532:65532
ENTRYPOINT ["python3", "-u", "/opt/protocol-target-lab/server.py"]
