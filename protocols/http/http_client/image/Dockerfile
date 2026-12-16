ARG BASE_IMAGE=ubuntu:24.04@sha256:4fbb8e6a8395de5a7550b33509421a2bafbc0aab6c06ba2cef9ebffbc7092d90
FROM ${BASE_IMAGE}
LABEL io.protocol-target-lab.http-request-worker="2"
COPY plab-http-client-worker /usr/bin/plab-http-client-worker
USER 65532:65532
ENTRYPOINT ["/usr/bin/plab-http-client-worker"]
