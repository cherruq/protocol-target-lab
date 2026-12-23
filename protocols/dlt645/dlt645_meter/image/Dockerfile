ARG BASE_IMAGE=python:3.12-slim-bookworm@sha256:e697c81897302a4c4333bade000d98038fbb21eb064f8ee1fd42d02ebcd9d337
FROM ${BASE_IMAGE}
LABEL org.opencontainers.image.title="protocol-target-lab-dlt645"
LABEL org.opencontainers.image.version="0.1.0"
LABEL io.protocol-target-lab.dlt645-response-schema="1" \
      io.protocol-target-lab.dlt645-client-schema="1" \
      org.opencontainers.image.licenses="MIT AND Python-2.0"
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1
WORKDIR /opt/protocol-target-lab
COPY protocols/dlt645/dlt645_meter/worker/server.py protocols/dlt645/dlt645_meter/worker/client.py protocols/dlt645/dlt645_meter/worker/common.py protocols/dlt645/dlt645_meter/worker/meter.py ./
COPY LICENSE /usr/share/doc/protocol-target-lab-dlt645/LICENSE-wrapper
COPY protocols/dlt645/dlt645_meter/image/Dockerfile protocols/dlt645/dlt645_meter/image/dependencies.lock.json protocols/dlt645/dlt645_meter/image/base-image.lock /usr/share/doc/protocol-target-lab-dlt645/build/
USER 65532:65532
ENTRYPOINT ["python3", "-u", "/opt/protocol-target-lab/server.py"]
