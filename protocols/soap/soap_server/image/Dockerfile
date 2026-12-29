ARG BASE_IMAGE=python:3.12-slim-bookworm@sha256:e697c81897302a4c4333bade000d98038fbb21eb064f8ee1fd42d02ebcd9d337
FROM ${BASE_IMAGE}
LABEL org.opencontainers.image.title="protocol-target-lab-soap"
LABEL org.opencontainers.image.version="0.1.0"
LABEL io.protocol-target-lab.soap-response-schema="1" \
      io.protocol-target-lab.soap-client-schema="1" \
      io.protocol-target-lab.tls-scenarios="1" \
      org.opencontainers.image.licenses="MIT AND Python-2.0"
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1
WORKDIR /opt/protocol-target-lab
COPY protocols/soap/soap_server/worker/soap_protocol.py \
     protocols/soap/soap_server/worker/server.py \
     protocols/soap/soap_server/worker/client.py \
     ./
COPY shared/tls/lab.crt shared/tls/lab.key ./tls/
COPY LICENSE /usr/share/doc/protocol-target-lab-soap/LICENSE-wrapper
COPY protocols/soap/soap_server/image/Dockerfile \
     protocols/soap/soap_server/image/dependencies.lock.json \
     protocols/soap/soap_server/image/base-image.lock \
     /usr/share/doc/protocol-target-lab-soap/build/
USER 65532:65532
ENTRYPOINT ["python3", "-u", "/opt/protocol-target-lab/server.py"]
