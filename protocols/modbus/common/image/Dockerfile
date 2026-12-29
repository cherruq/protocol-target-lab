ARG BASE_IMAGE=python:3.12-slim-bookworm@sha256:e697c81897302a4c4333bade000d98038fbb21eb064f8ee1fd42d02ebcd9d337
FROM ${BASE_IMAGE} AS dependencies
COPY protocols/modbus/common/image/third-party/pymodbus-3.17.0-py3-none-any.whl /deps/
COPY protocols/modbus/common/image/requirements.lock /deps/requirements.lock
RUN python3 -m pip install --no-cache-dir --no-index --no-deps --require-hashes --find-links=/deps --target=/opt/deps -r /deps/requirements.lock

FROM ${BASE_IMAGE}
LABEL org.opencontainers.image.title="protocol-target-lab-modbus"
LABEL org.opencontainers.image.version="0.1.0"
LABEL io.protocol-target-lab.modbus-response-schema="1" \
      io.protocol-target-lab.modbus-client-schema="1" \
      io.protocol-target-lab.pymodbus-version="3.17.0" \
      org.opencontainers.image.licenses="MIT AND BSD-3-Clause"
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1 PYTHONPATH=/opt/deps:/opt/protocol-target-lab
WORKDIR /opt/protocol-target-lab
COPY --from=dependencies /opt/deps/ /opt/deps/
COPY protocols/modbus/common/lib/*.py ./
COPY protocols/modbus/*/worker/*.py ./
COPY protocols/modbus/common/image/third-party/ /usr/share/doc/protocol-target-lab-modbus/dependencies/
COPY protocols/modbus/common/image/Dockerfile \
     protocols/modbus/common/image/base-image.lock \
     protocols/modbus/common/image/dependencies.lock.json \
     protocols/modbus/common/image/requirements.lock \
     /usr/share/doc/protocol-target-lab-modbus/build/
COPY LICENSE /usr/share/doc/protocol-target-lab-modbus/LICENSE-wrapper
USER 65532:65532
ENTRYPOINT ["python3", "-u"]
