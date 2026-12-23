ARG BASE_IMAGE=python:3.12-slim-bookworm@sha256:e697c81897302a4c4333bade000d98038fbb21eb064f8ee1fd42d02ebcd9d337
FROM ${BASE_IMAGE}
LABEL org.opencontainers.image.title="protocol-target-lab-vxlan"
LABEL org.opencontainers.image.version="0.1.0"
LABEL io.protocol-target-lab.vxlan-response-schema="1" \
      io.protocol-target-lab.vxlan-client-schema="1" \
      io.protocol-target-lab.vxlan-control-schema="1" \
      io.protocol-target-lab.vxlan-observer-schema="1" \
      org.opencontainers.image.licenses="MIT AND Python-2.0"
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1
WORKDIR /opt/protocol-target-lab
COPY protocols/vxlan/vxlan_arp_responder/worker/server.py protocols/vxlan/vxlan_arp_responder/worker/client.py protocols/vxlan/vxlan_arp_responder/worker/vxlan_wire.py ./
COPY LICENSE /usr/share/doc/protocol-target-lab-vxlan/LICENSE-wrapper
COPY protocols/vxlan/vxlan_arp_responder/image/Dockerfile protocols/vxlan/vxlan_arp_responder/image/dependencies.lock.json protocols/vxlan/vxlan_arp_responder/image/base-image.lock protocols/vxlan/vxlan_arp_responder/image/NOTICE /usr/share/doc/protocol-target-lab-vxlan/build/
USER 0:0
ENTRYPOINT ["python3","-u","/opt/protocol-target-lab/server.py"]
