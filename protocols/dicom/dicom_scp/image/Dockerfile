ARG BASE_IMAGE=python:3.12-slim-bookworm@sha256:e697c81897302a4c4333bade000d98038fbb21eb064f8ee1fd42d02ebcd9d337
FROM ${BASE_IMAGE} AS dependencies
COPY protocols/dicom/dicom_scp/image/third-party/pydicom-3.0.2-py3-none-any.whl \
     protocols/dicom/dicom_scp/image/third-party/pynetdicom-3.0.4-py3-none-any.whl \
     /deps/
COPY protocols/dicom/dicom_scp/image/requirements.lock /deps/requirements.lock
RUN python3 -m pip install --no-cache-dir --no-index --no-deps --require-hashes --find-links=/deps --target=/opt/deps -r /deps/requirements.lock

FROM ${BASE_IMAGE}
LABEL org.opencontainers.image.title="protocol-target-lab-dicom"
LABEL org.opencontainers.image.version="0.1.0"
LABEL io.protocol-target-lab.dicom-response-schema="1" \
      io.protocol-target-lab.dicom-client-schema="1" \
      io.protocol-target-lab.pynetdicom-version="3.0.4" \
      io.protocol-target-lab.pydicom-version="3.0.2" \
      io.protocol-target-lab.tls-scenarios="1" \
      org.opencontainers.image.licenses="MIT AND BSD-3-Clause"
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1 PYTHONPATH=/opt/deps
WORKDIR /opt/protocol-target-lab
COPY --from=dependencies /opt/deps/ /opt/deps/
COPY protocols/dicom/dicom_scp/worker/dicom_config.py \
     protocols/dicom/dicom_scp/worker/server.py \
     protocols/dicom/dicom_scp/worker/client.py \
     ./
COPY shared/tls/lab.crt shared/tls/lab.key ./tls/
COPY protocols/dicom/dicom_scp/image/third-party/ /usr/share/doc/protocol-target-lab-dicom/dependencies/
COPY protocols/dicom/dicom_scp/image/Dockerfile \
     protocols/dicom/dicom_scp/image/base-image.lock \
     protocols/dicom/dicom_scp/image/dependencies.lock.json \
     protocols/dicom/dicom_scp/image/requirements.lock \
     /usr/share/doc/protocol-target-lab-dicom/build/
COPY LICENSE /usr/share/doc/protocol-target-lab-dicom/LICENSE-wrapper
USER 65532:65532
ENTRYPOINT ["python3", "-u", "/opt/protocol-target-lab/server.py"]
