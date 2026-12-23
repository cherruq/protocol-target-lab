# Public base identity is also recorded in protocols/http/http_server/image/base-image.lock.
ARG BASE_IMAGE=python:3.12-slim-bookworm@sha256:e697c81897302a4c4333bade000d98038fbb21eb064f8ee1fd42d02ebcd9d337
FROM ${BASE_IMAGE}
LABEL org.opencontainers.image.title="protocol-target-lab-http"
LABEL org.opencontainers.image.version="0.5.0"
LABEL org.opencontainers.image.licenses="MIT"
LABEL io.protocol-target-lab.tls-scenarios="1"
LABEL io.protocol-target-lab.http-response-schema="2"
LABEL io.protocol-target-lab.http-client-schema="1"
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1
WORKDIR /opt/protocol-target-lab
COPY protocols/http/http_server/worker/server.py protocols/http/http_server/worker/scenarios.py ./
COPY protocols/http/common/tls/ ./tls/
COPY protocols/http/http_server/worker/client.py ./client.py
COPY protocols/http/http_server/tests/http_smoke.py ./http_smoke.py
USER 65532:65532
ENTRYPOINT ["python3", "-u", "/opt/protocol-target-lab/server.py"]
