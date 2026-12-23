ARG BASE_IMAGE=python:3.12-slim-bookworm@sha256:e697c81897302a4c4333bade000d98038fbb21eb064f8ee1fd42d02ebcd9d337
FROM ${BASE_IMAGE}
LABEL org.opencontainers.image.title="protocol-target-lab-arp-client"
LABEL org.opencontainers.image.version="0.3.0"
LABEL io.protocol-target-lab.arp-client-request-schema="1" \
      io.protocol-target-lab.arp-client-response-schema="1" \
      io.protocol-target-lab.arp-client-client-schema="1" \
      io.protocol-target-lab.arp-client-control-schema="1" \
      io.protocol-target-lab.arp-client-finite-schema="1" \
      io.protocol-target-lab.arp-client-whois-discovery-schema="1" \
      io.protocol-target-lab.arp-client-observer-schema="1" \
      org.opencontainers.image.licenses="MIT AND Python-2.0"
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1
WORKDIR /opt/protocol-target-lab
COPY protocols/arp/arp_client/worker/server.py protocols/arp/arp_client/worker/client.py protocols/arp/arp_client/worker/arp_wire.py ./
COPY LICENSE /usr/share/doc/protocol-target-lab-arp-client/LICENSE-wrapper
COPY protocols/arp/arp_client/image/Dockerfile protocols/arp/arp_client/image/dependencies.lock.json protocols/arp/arp_client/image/base-image.lock protocols/arp/arp_client/image/NOTICE /usr/share/doc/protocol-target-lab-arp-client/build/
USER 0:0
ENTRYPOINT ["python3","-u","/opt/protocol-target-lab/server.py"]
