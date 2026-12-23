# CI/CD Workflows

This directory contains GitHub Actions workflows for the DOL 2.0 Local-First project.

## Workflows

### 1. `local-first-ci.yml` - Local-First CI Pipeline

Comprehensive CI/CD pipeline for local-first WASM artifacts with performance budget enforcement.

**Triggers:**
- Push to `main`, `develop`, `feature/local-first` branches
- Pull requests to `main`
- Manual workflow dispatch

**Jobs:**

#### Test Suite (`test`)
- Runs all Rust tests with `--all-features`
- Includes doc tests
- Duration: ~5 minutes

#### CRDT Property Tests (`crdt-property-tests`)
- Runs property-based tests with **100,000 iterations**
- Tests CRDT convergence properties
- Ensures eventually consistent behavior across all scenarios
- Duration: ~10-15 minutes
- Environment:
  - `PROPTEST_CASES=100000`
  - `PROPTEST_MAX_SHRINK_ITERS=10000`

#### WASM Build & Size Check (`wasm-build`)
- Compiles Rust to WASM target
- Optimizes with `wasm-opt -Oz`
- **Enforces 100KB gzipped size budget per module**
- Fails CI if budget exceeded
- Generates size report in GitHub Actions summary
- Duration: ~5-10 minutes

#### Integration Summary (`integration`)
- Aggregates all job results
- Provides consolidated CI report
- Fails if any required job fails

**Artifacts:**
- WASM modules (optimized + gzipped)
- Failing property test seeds (`proptest-regressions/`), on failure

### 2. `ci.yml` - Main CI Pipeline

Standard Rust CI pipeline with:
- Code formatting (`cargo fmt`)
- Linting (`cargo clippy`)
- Cross-platform tests (Ubuntu, Windows; macOS too on pushes to main and tags, not on pull requests)
- Documentation build
- Code coverage (Codecov)

### 3. `hir-ci.yml` - HIR Compilation

Specialized workflow for HIR (High-Level Intermediate Representation) tests.

### 4. `npm.yml` - NPM Package CI

Workflow for JavaScript/TypeScript packages (if applicable).

### 5. `release.yml` - Release Automation

Automated release workflow:
- Triggered on version tags (`v*`)
- Creates GitHub releases
- Publishes to crates.io
- Generates release notes

## Scripts

### `scripts/wasm-size-budget.sh`

Enforces WASM size budgets in CI.

**Usage:**
```bash
./scripts/wasm-size-budget.sh <input.wasm> [budget_kb]
```

**Features:**
- Optimizes WASM with `wasm-opt -Oz`
- Gzip compresses output
- Checks against size budget (default: 100KB)
- Fails with exit code 1 if budget exceeded
- Provides detailed size breakdown

**Example:**
```bash
./scripts/wasm-size-budget.sh target/wasm32-unknown-unknown/release/vudo.wasm
```

**Output:**
```
━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
WASM Size Budget Enforcement
━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━

Original size:  250 KB
Optimized size: 120 KB (-52.0% reduction)
Gzipped size:   85 KB (-66.0% total reduction)

✅ Size budget met!
  Gzipped: 85 KB
  Budget:  100 KB
  Margin:  15 KB under budget

PASS
```

### `scripts/publish-wasm.sh`

Publishes WASM modules to registry.

**Usage:**
```bash
./scripts/publish-wasm.sh <module-name> <version> [registry-type]
```

**Registry Types:**
- `s3`: AWS S3 bucket
- `npm`: npm registry
- `http`: Custom HTTP endpoint

**Example:**
```bash
# Publish to S3
WASM_REGISTRY_S3_BUCKET=vudo-wasm-modules \
  ./scripts/publish-wasm.sh vudo-state 0.1.0 s3

# Publish to npm
WASM_REGISTRY_NPM_SCOPE=@vudo \
  ./scripts/publish-wasm.sh vudo-state 0.1.0 npm
```

## Running Locally

### Run Full CI Suite
```bash
# Install dependencies
cargo build --all-features

# Run tests
cargo test --all-features --workspace

# Run property tests (100K iterations)
cd crates/dol-test
PROPTEST_CASES=100000 cargo test --release

# Build WASM
cargo build --target wasm32-unknown-unknown --release

# Check WASM size
./scripts/wasm-size-budget.sh target/wasm32-unknown-unknown/release/*.wasm

```

## CI Pipeline Duration

| Job | Duration | Can Fail CI |
|-----|----------|-------------|
| Test Suite | ~5 min | Yes |
| CRDT Property Tests | ~5 min | Yes |
| WASM Build & Size | ~10 min | Yes |
| **Total (parallel)** | **~10 min** | - |

## Size Budget Enforcement

The CI pipeline **fails** if a compiled WASM module is over budget: each
module must be under 100KB gzipped (`scripts/wasm-size-budget.sh`).

## Troubleshooting

### WASM Size Budget Failure

If WASM size exceeds budget:

1. **Enable LTO** in `Cargo.toml`:
   ```toml
   [profile.release]
   opt-level = 'z'  # Optimize for size
   lto = true
   codegen-units = 1
   strip = true
   panic = 'abort'
   ```

2. **Remove unused dependencies**:
   ```bash
   cargo tree --duplicate
   cargo udeps
   ```

3. **Use feature flags** to minimize included code:
   ```bash
   cargo build --target wasm32-unknown-unknown --release --no-default-features --features minimal
   ```

4. **Review imports** and remove unused code

### Property Test Failures

If property tests fail:

1. Check `proptest-regressions/` for reproducible failures
2. Review failing test case in CI logs
3. Run locally with same seed:
   ```bash
   PROPTEST_CASES=100000 cargo test -- --nocapture
   ```

## Maintenance

### Adding New WASM Modules

To add size checks for new WASM modules:

1. Build module for `wasm32-unknown-unknown` target
2. CI automatically checks all `.wasm` files
3. Ensure module size <100KB gzipped

## Contact

For CI/CD issues, contact the DevOps team or open an issue on GitHub.
