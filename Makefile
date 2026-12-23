SHELL := /bin/bash
.DEFAULT_GOAL := help
OFFLINE ?= 0
ARCH ?= amd64
ASSET_DIR ?= dist/role-assets
export OFFLINE ARCH

.PHONY: help fetch-deps verify-deps build build-ubuntu24 images role-assets deb smoke licenses test
help:
	@printf '%s\n' 'Protocol Target Lab' \
	    'make fetch-deps     Prepare locked build and runtime dependencies' \
	    'make verify-deps    Verify local dependencies' \
	    'make build          Build Web and the native manager' \
	    'make build-ubuntu24 Build the supported distribution baseline' \
	    'make images         Build runtime images (optional ROLE=<role_id>)' \
	    'make role-assets    Export images to a new ASSET_DIR (optional ROLE=<role_id>)' \
	    'make deb            Package the manager (PLAB_BINARY=...)' \
	    'make smoke          Run role smoke checks (optional ROLE=<role_id>)' \
	    'make test           Run worker, license, frontend and Rust checks'

fetch-deps:
	./scripts/fetch-deps.sh
verify-deps:
	./scripts/verify-deps.sh
build:
	./scripts/build.sh
build-ubuntu24:
	./scripts/build-ubuntu24.sh
images:
	python3 -B scripts/roles.py build $(ROLE)
role-assets:
	python3 -B scripts/export-role-assets.py "$(ASSET_DIR)" $(if $(ROLE),--role $(ROLE))
deb:
	./scripts/package-deb.sh
smoke:
	./scripts/smoke.sh $(ROLE)
licenses:
	python3 scripts/collect-third-party-licenses.py

.PHONY: check-roles
check-roles:
	python3 -B scripts/roles.py check
	python3 -B -m unittest discover -s scripts -p 'test_*.py'

test: check-roles
	python3 -B scripts/roles.py test
	python3 scripts/collect-third-party-licenses.py --check
	cd frontend && npm test && npm run typecheck && npm run build
	cargo fmt --all -- --check
	cargo test --locked

.PHONY: test-module
test-module: check-roles
	cd frontend && npm run build -- --mode test-role --outDir ../build/test-web --emptyOutDir
	cargo build --locked --features test-role --bin protocol-target-lab
	cp target/debug/protocol-target-lab build/test-manager
	cargo build --locked --bin protocol-target-lab
	node public-tests/module-browser.mjs build/test-manager

.PHONY: test-pair
test-pair: check-roles
	cd frontend && npm run build -- --mode test-pair --outDir ../build/pair-web --emptyOutDir
	cargo build --locked --features test-pair --bin protocol-target-lab
	cp target/debug/protocol-target-lab build/pair-manager
	cargo build --locked --bin protocol-target-lab
	PLAB_TEST_PAIR=1 python3 -B scripts/roles.py build test_pair_client
	python3 -B protocols/test_pair/common/tests/integration.py build/pair-manager
