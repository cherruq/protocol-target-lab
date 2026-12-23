ARG BASE_IMAGE=python:3.12-slim-bookworm@sha256:e697c81897302a4c4333bade000d98038fbb21eb064f8ee1fd42d02ebcd9d337
ARG BUILD_IMAGE=protocol-target-lab/mqtt-sn-build:1.5.1

FROM ${BUILD_IMAGE} AS native-build
COPY protocols/mqtt_sn/mqtt_sn_gateway/image/third-party/paho-mqtt-sn/paho-mqtt-sn-e1e1b733.tar.gz /src/paho.tar.gz
COPY protocols/mqtt_sn/mqtt_sn_gateway/image/third-party/paho-mqtt-sn/patches /src/patches
RUN echo '948df5e211017f02f56ceea934c00b7b11465f30b1fe9d46257ed9cc5411c472  /src/paho.tar.gz' | sha256sum -c - \
    && python3 -c "import tarfile; tarfile.open('/src/paho.tar.gz').extractall('/src',filter='data')" \
    && python3 /src/patches/apply.py /src/paho.mqtt-sn.embedded-c-e1e1b733e0fecef6bed92798d7f6d6440d9026f2 \
    && cmake -S /src/paho.mqtt-sn.embedded-c-e1e1b733e0fecef6bed92798d7f6d6440d9026f2 -B /build -DSENSORNET=udp -DCMAKE_BUILD_TYPE=Release \
    && cmake --build /build --target MQTT-SNGateway -j2 \
    && install -D -m0755 /src/paho.mqtt-sn.embedded-c-e1e1b733e0fecef6bed92798d7f6d6440d9026f2/MQTTSNGateway/bin/MQTT-SNGateway /out/MQTT-SNGateway \
    && install -D -m0755 /build/MQTTSNPacket/src/libMQTTSNPacket.so /out/libMQTTSNPacket.so

FROM ${BUILD_IMAGE} AS broker-build
WORKDIR /src
COPY protocols/mqtt_sn/mqtt_sn_gateway/image/third-party/mosquitto/mosquitto-2.0.18.tar.gz ./mosquitto-2.0.18.tar.gz
COPY protocols/mqtt_sn/mqtt_sn_gateway/image/third-party/mosquitto/patches/ ./patches/
RUN echo 'd665fe7d0032881b1371a47f34169ee4edab67903b2cd2b4c083822823f4448a  mosquitto-2.0.18.tar.gz' | sha256sum -c - \
    && python3 -c "import tarfile; tarfile.open('mosquitto-2.0.18.tar.gz').extractall(filter='data')" \
    && python3 patches/apply.py mosquitto-2.0.18 \
    && make -C mosquitto-2.0.18/src -j2 WITH_TLS=no WITH_TLS_PSK=no WITH_CJSON=no WITH_WEBSOCKETS=no WITH_SYSTEMD=no WITH_BRIDGE=no WITH_PERSISTENCE=no WITH_CONTROL=no WITH_DOCS=no \
    && install -D -m 0755 mosquitto-2.0.18/src/mosquitto /out/mosquitto

FROM ${BASE_IMAGE}
LABEL org.opencontainers.image.title="protocol-target-lab-mqtt-sn" \
      org.opencontainers.image.version="0.1.1" \
      io.protocol-target-lab.mqtt-sn-response-schema="1" \
      io.protocol-target-lab.mqtt-sn-client-schema="1" \
      io.protocol-target-lab.mqtt-sn-register-capacity="bounded-v1" \
      io.protocol-target-lab.paho-mqtt-sn-version="1.5.1" \
      io.protocol-target-lab.mqtt-sn-broker-packet-size="full-v1" \
      org.opencontainers.image.licenses="MIT AND (EPL-2.0 OR BSD-3-Clause) AND BSD-1-Clause AND Apache-2.0"
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1
COPY --from=native-build /out/MQTT-SNGateway /usr/local/sbin/MQTT-SNGateway
COPY --from=native-build /out/libMQTTSNPacket.so /usr/local/lib/libMQTTSNPacket.so
COPY --from=broker-build /out/mosquitto /usr/local/sbin/mosquitto
WORKDIR /opt/protocol-target-lab
COPY protocols/mqtt_sn/mqtt_sn_gateway/worker/server.py \
     protocols/mqtt_sn/mqtt_sn_gateway/worker/client.py \
     protocols/mqtt_sn/mqtt_sn_gateway/worker/mqttsn_wire.py \
     protocols/mqtt_sn/mqtt_sn_gateway/worker/mqtt_wire.py \
     ./
COPY protocols/mqtt_sn/mqtt_sn_gateway/image/third-party/paho-mqtt-sn/ /usr/share/doc/protocol-target-lab-mqtt-sn/paho/
COPY protocols/mqtt_sn/mqtt_sn_gateway/image/third-party/mosquitto/ /usr/share/doc/protocol-target-lab-mqtt-sn/broker/
COPY protocols/mqtt_sn/mqtt_sn_gateway/image/Dockerfile \
     protocols/mqtt_sn/mqtt_sn_gateway/image/build.Dockerfile \
     protocols/mqtt_sn/mqtt_sn_gateway/image/base-image.lock \
     protocols/mqtt_sn/mqtt_sn_gateway/image/dependencies.lock.json \
     /usr/share/doc/protocol-target-lab-mqtt-sn/build/
COPY LICENSE /usr/share/doc/protocol-target-lab-mqtt-sn/LICENSE-wrapper
RUN mkdir -p /run/protocol-target-lab/mqtt-sn && chown -R 65532:65532 /run/protocol-target-lab \
    && ldconfig && test -x /usr/bin/stdbuf \
    && ldd /usr/local/sbin/MQTT-SNGateway && ! ldd /usr/local/sbin/MQTT-SNGateway | grep "not found" \
    && ldd /usr/local/sbin/mosquitto && ! ldd /usr/local/sbin/mosquitto | grep "not found"
USER 65532:65532
ENTRYPOINT ["python3", "-u", "/opt/protocol-target-lab/server.py"]
