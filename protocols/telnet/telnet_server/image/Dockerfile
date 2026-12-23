ARG BASE_IMAGE=python:3.12-slim-bookworm@sha256:e697c81897302a4c4333bade000d98038fbb21eb064f8ee1fd42d02ebcd9d337
FROM ${BASE_IMAGE} AS dependencies
COPY protocols/telnet/telnet_server/image/third-party/telnetlib3-4.0.3-py3-none-any.whl \
     protocols/telnet/telnet_server/image/third-party/wcwidth-0.6.0-py3-none-any.whl \
     /deps/
COPY protocols/telnet/telnet_server/image/requirements.lock /deps/requirements.lock
RUN python3 -m pip install --no-cache-dir --no-index --no-deps --require-hashes --find-links=/deps --target=/opt/deps -r /deps/requirements.lock

FROM ${BASE_IMAGE}
LABEL org.opencontainers.image.title="protocol-target-lab-telnet"
LABEL org.opencontainers.image.version="0.1.0"
LABEL io.protocol-target-lab.telnet-response-schema="1" \
      io.protocol-target-lab.telnet-client-schema="1" \
      io.protocol-target-lab.telnetlib3-version="4.0.3" \
      org.opencontainers.image.licenses="MIT AND ISC AND Python-2.0"
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1 PYTHONPATH=/opt/deps
WORKDIR /opt/protocol-target-lab
COPY --from=dependencies /opt/deps/ /opt/deps/
COPY protocols/telnet/telnet_server/worker/server.py \
     protocols/telnet/telnet_server/worker/client.py \
     protocols/telnet/telnet_server/worker/telnet_wire.py \
     ./
COPY protocols/telnet/telnet_server/image/third-party/ /usr/share/doc/protocol-target-lab-telnet/dependencies/
COPY protocols/telnet/telnet_server/image/Dockerfile \
     protocols/telnet/telnet_server/image/base-image.lock \
     protocols/telnet/telnet_server/image/dependencies.lock.json \
     protocols/telnet/telnet_server/image/requirements.lock \
     /usr/share/doc/protocol-target-lab-telnet/build/
COPY LICENSE /usr/share/doc/protocol-target-lab-telnet/LICENSE-wrapper
USER 65532:65532
ENTRYPOINT ["python3", "-u", "/opt/protocol-target-lab/server.py"]
