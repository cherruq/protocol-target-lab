ARG BASE_IMAGE=python:3.12-slim-bookworm@sha256:e697c81897302a4c4333bade000d98038fbb21eb064f8ee1fd42d02ebcd9d337
ARG BUILD_IMAGE=protocol-target-lab/profinet-build:0.2.0

FROM ${BUILD_IMAGE} AS native-build
COPY protocols/profinet/profinet_target/image/third-party/profinet /input/
COPY protocols/profinet/profinet_target/image/native /native/
RUN python3 - <<'PY'
import hashlib, json, pathlib, tarfile
root = pathlib.Path('/source')
root.mkdir()
for item in json.load(open('/input/sources.lock.json')):
    archive = pathlib.Path('/input') / pathlib.Path(item['file']).name
    assert hashlib.sha256(archive.read_bytes()).hexdigest() == item['sha256']
    with tarfile.open(archive) as tar:
        tar.extractall(root, filter='data')
PY
RUN python3 /native/build.py /source /build \
    && mkdir /out \
    && cp /build/pn_dev /out/pn_native \
    && /out/pn_native --abi > /out/native-abi.json \
    && sha256sum /out/pn_native | awk '{print $1}' > /out/native-binary.sha256

FROM ${BASE_IMAGE}
LABEL org.opencontainers.image.title="protocol-target-lab-profinet" \
      org.opencontainers.image.version="0.1.1" \
      io.protocol-target-lab.profinet-request-schema="1" \
      io.protocol-target-lab.profinet-response-schema="1" \
      io.protocol-target-lab.profinet-client-schema="1" \
      io.protocol-target-lab.profinet-control-schema="1" \
      io.protocol-target-lab.profinet-observer-schema="1" \
      io.protocol-target-lab.profinet-native-schema="1" \
      io.protocol-target-lab.profinet-native-abi="pnet-v0.2.0-linux-x86_64-v1" \
      org.opencontainers.image.licenses="MIT AND GPL-3.0-only AND BSD-3-Clause AND Python-2.0"
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1
WORKDIR /opt/protocol-target-lab
COPY protocols/profinet/profinet_target/worker/server.py \
     protocols/profinet/profinet_target/worker/client.py \
     protocols/profinet/profinet_target/worker/config.py \
     protocols/profinet/profinet_target/worker/net.py \
     protocols/profinet/profinet_target/worker/ptcp.py \
     protocols/profinet/profinet_target/worker/profinet_identity.py \
     protocols/profinet/profinet_target/worker/runtime-contract.json \
     ./
COPY --from=native-build /out/ ./native/
COPY protocols/profinet/profinet_target/worker/set_network_parameters ./native/set_network_parameters
COPY protocols/profinet/profinet_target/image/third-party/profinet /usr/share/doc/protocol-target-lab-profinet/sources/
COPY protocols/profinet/profinet_target/image/native /usr/share/doc/protocol-target-lab-profinet/native/
COPY protocols/profinet/profinet_target/image/Dockerfile \
     protocols/profinet/profinet_target/image/build.Dockerfile \
     protocols/profinet/profinet_target/image/base-image.lock \
     protocols/profinet/profinet_target/image/dependencies.lock.json \
     protocols/profinet/profinet_target/image/NOTICE \
     /usr/share/doc/protocol-target-lab-profinet/build/
COPY LICENSE /usr/share/doc/protocol-target-lab-profinet/LICENSE-wrapper
RUN chmod 755 native/pn_native native/set_network_parameters profinet_identity.py
USER 0:0
ENTRYPOINT ["python3", "-u", "/opt/protocol-target-lab/server.py"]
