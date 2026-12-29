.PHONY: install dev test lint ci-lint format build-rust install-rust build-fs-mcp install-fs-mcp build-cli-anything install-cli-anything contract-cli clean sweep start stop backup docs

ROOT := $(shell pwd)
VENV := $(ROOT)/.venv

# Rust servers (mcp-core-rs, rust-fs-mcp) build paths.
CARGO ?= cargo
RUST_DIR := $(ROOT)/rust/mcp-core
FS_MCP_DIR := $(ROOT)/rust/fs-mcp
CLI_ANYTHING_DIR := $(ROOT)/rust/cli-anything
BIN_DIR := $(ROOT)/bin

# Prefer the project-local virtualenv on developer machines, but fall back to
# the ambient interpreter/tools so `make test` and `make lint` also work in CI,
# where dependencies are installed into the runner's Python (see
# .github/workflows/ci.yml). Without this fallback CI died with:
#   make: .venv/bin/python: No such file or directory
ifeq ($(wildcard $(VENV)/bin/python),)
PYTHON := python3
PIP := python3 -m pip
RUFF := ruff
PYTEST := python3 -m pytest
else
PYTHON := $(VENV)/bin/python
PIP := $(VENV)/bin/pip
RUFF := $(VENV)/bin/ruff
PYTEST := $(VENV)/bin/python -m pytest
endif

install:
	python3 -m venv $(VENV) || true
	$(PIP) install --upgrade pip
	$(PIP) install -e ".[dev]"

dev:
	$(PIP) install -e ".[dev]"

test:
	$(PYTEST) tests/ -v

lint:
	$(RUFF) check shared servers tests scripts
	$(RUFF) format --check shared servers tests scripts

# Validate the CI definitions themselves, before pushing. Two layers:
#   1. scripts/validate_workflows.py — deterministic YAML/schema checks
#   2. scripts/run_actionlint.sh     — semantic checks (deprecated actions,
#                                      needs/matrix refs, shellcheck)
# Set ACTIONLINT_REQUIRED=1 to fail instead of skipping when actionlint and
# docker are both unavailable.
ci-lint:
	$(PYTHON) scripts/validate_workflows.py
	bash scripts/run_actionlint.sh

format:
	$(RUFF) check --fix shared servers tests scripts
	$(RUFF) format shared servers tests scripts

build-rust:
	cd $(RUST_DIR) && $(CARGO) build --release --locked

install-rust: build-rust
	mkdir -p $(BIN_DIR)
	cp $(RUST_DIR)/target/release/mcp-core-rs $(BIN_DIR)/mcp-core-rs.new
	mv $(BIN_DIR)/mcp-core-rs.new $(BIN_DIR)/mcp-core-rs

build-fs-mcp:
	cd $(FS_MCP_DIR) && $(CARGO) build --release --locked

install-fs-mcp: build-fs-mcp
	mkdir -p $(BIN_DIR)
	cp $(FS_MCP_DIR)/target/release/rust-fs-mcp $(BIN_DIR)/rust-fs-mcp.new
	mv $(BIN_DIR)/rust-fs-mcp.new $(BIN_DIR)/rust-fs-mcp

build-cli-anything:
	cd $(CLI_ANYTHING_DIR) && $(CARGO) build --release --locked

install-cli-anything: build-cli-anything
	mkdir -p $(BIN_DIR)
	cp $(CLI_ANYTHING_DIR)/target/release/cli-anything $(BIN_DIR)/cli-anything.new
	mv $(BIN_DIR)/cli-anything.new $(BIN_DIR)/cli-anything

contract-cli: install-rust install-fs-mcp install-cli-anything
	$(PYTHON) tests/contract_cli_anything.py

clean:
	find . -type d -name __pycache__ -exec rm -rf {} + 2>/dev/null || true
	find . -type d -name .mypy_cache -exec rm -rf {} + 2>/dev/null || true
	find . -type d -name .pytest_cache -exec rm -rf {} + 2>/dev/null || true
	find . -type d -name .ruff_cache -exec rm -rf {} + 2>/dev/null || true

sweep:
	@echo "Menyapu Sandbox: Menghapus script eksperimen (lebih dari 7 hari) di operasional/sandbox/..."
	find $(ROOT)/operasional/sandbox/ -type f -mtime +7 -exec rm -f {} + 2>/dev/null || true
	@echo "Menyapu Logs: Menghapus log (lebih dari 30 hari) di output/logs/..."
	find $(ROOT)/output/logs/ -type f -name "*.log" -mtime +30 -exec rm -f {} + 2>/dev/null || true
	@echo "Pemeliharaan rutin struktur MCP selesai!"

start:
	bash $(ROOT)/scripts/start-all.sh

stop:
	bash $(ROOT)/scripts/stop-all.sh

backup:
	bash $(ROOT)/scripts/backup.sh

docs:
	@echo "Documentation is in README.md, ARCHITECTURE.md, MEMORY.md, KNOWLEDGE.md,"
	@echo "SKILLS.md, OCTOFS.md, SECURITY.md, DEPLOYMENT.md, ROADMAP.md and TASKS.md."