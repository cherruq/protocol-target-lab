ARG BASE_IMAGE=python:3.12-slim-bookworm@sha256:e697c81897302a4c4333bade000d98038fbb21eb064f8ee1fd42d02ebcd9d337
FROM ${BASE_IMAGE}
LABEL io.protocol-target-lab.fixture-pair="1"
WORKDIR /pair
COPY protocols/test_pair/common/lib/reading.py ./
COPY protocols/test_pair/*/worker/*.py ./
USER 65532:65532
ENTRYPOINT ["python3","-u"]
