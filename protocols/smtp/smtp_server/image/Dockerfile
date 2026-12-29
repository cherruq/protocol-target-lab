ARG BASE_IMAGE=python:3.12-slim-bookworm@sha256:e697c81897302a4c4333bade000d98038fbb21eb064f8ee1fd42d02ebcd9d337
FROM ${BASE_IMAGE} AS dependencies
COPY protocols/smtp/smtp_server/image/third-party/aiosmtpd-1.4.6-py3-none-any.whl \
     protocols/smtp/smtp_server/image/third-party/atpublic-9.0.0-py3-none-any.whl \
     protocols/smtp/smtp_server/image/third-party/attrs-26.1.0-py3-none-any.whl \
     /deps/
COPY protocols/smtp/smtp_server/image/requirements.lock /deps/requirements.lock
RUN python3 -m pip install --no-cache-dir --no-index --no-deps --require-hashes --find-links=/deps --target=/opt/deps -r /deps/requirements.lock

FROM ${BASE_IMAGE}
LABEL org.opencontainers.image.title="protocol-target-lab-smtp"
LABEL org.opencontainers.image.version="0.1.0"
LABEL io.protocol-target-lab.smtp-response-schema="1" \
      io.protocol-target-lab.smtp-client-schema="1" \
      io.protocol-target-lab.aiosmtpd-version="1.4.6" \
      io.protocol-target-lab.tls-scenarios="1" \
      org.opencontainers.image.licenses="MIT AND Apache-2.0 AND Python-2.0"
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1 PYTHONPATH=/opt/deps
WORKDIR /opt/protocol-target-lab
COPY --from=dependencies /opt/deps/ /opt/deps/
COPY protocols/smtp/smtp_server/worker/smtp_config.py \
     protocols/smtp/smtp_server/worker/server.py \
     protocols/smtp/smtp_server/worker/client.py \
     ./
COPY shared/tls/lab.crt shared/tls/lab.key ./tls/
COPY protocols/smtp/smtp_server/image/third-party/ /usr/share/doc/protocol-target-lab-smtp/dependencies/
COPY protocols/smtp/smtp_server/image/Dockerfile \
     protocols/smtp/smtp_server/image/base-image.lock \
     protocols/smtp/smtp_server/image/dependencies.lock.json \
     protocols/smtp/smtp_server/image/requirements.lock \
     /usr/share/doc/protocol-target-lab-smtp/build/
COPY LICENSE /usr/share/doc/protocol-target-lab-smtp/LICENSE-wrapper
USER 65532:65532
ENTRYPOINT ["python3", "-u", "/opt/protocol-target-lab/server.py"]
