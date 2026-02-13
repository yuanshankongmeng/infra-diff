# infra-diff

A Kubernetes manifest diff tool that compares YAML/JSON files and produces human-friendly, kind-specific summaries of changes.

## Overview

`infra-diff` helps you understand what changed between two versions of Kubernetes manifests by:
- Comparing individual resources across files or entire directories
- Generating semantic, human-readable change summaries tailored to each resource type
- Filtering by namespace, kind, or specific fields
- Providing structured diff output with RFC 6901 JSON Pointer paths

Unlike generic YAML diff tools, `infra-diff` understands Kubernetes semantics and highlights meaningful changes like container image updates, replica count adjustments, or service type modifications.

## Features

- **Smart Matching**: Automatically matches resources between old and new manifests by kind, namespace, and name
- **Kind-Specific Summaries**: Tailored change descriptions for common Kubernetes resources:
  - Workloads (Deployment, StatefulSet, DaemonSet, Job, CronJob)
  - Services and Ingress
  - ConfigMaps and Secrets (with value masking for secrets)
  - RBAC (Role, ClusterRole, RoleBinding, ClusterRoleBinding)
  - HorizontalPodAutoscaler, PodDisruptionBudget
- **Flexible Input**: Compare individual files or entire directories of manifests
- **Field Filtering**: Ignore specific fields using JSON Pointer syntax (e.g., ignore status, annotations)
- **Namespace & Kind Filtering**: Focus on specific resource types or namespaces
- **Exit Code Support**: Fail CI/CD pipelines when changes are detected
- **Raw Diff Mode**: View low-level structural changes alongside summaries

## Installation

### From Source

```bash
git clone https://github.com/yourusername/infra-diff.git
cd infra-diff
cargo build --release
```

The binary will be available at `target/release/infra-diff`.

### Add to PATH

```bash
# macOS/Linux
sudo cp target/release/infra-diff /usr/local/bin/

# Or add to your shell profile
export PATH="$PATH:/path/to/infra-diff/target/release"
```

## Usage

### Basic Usage

Compare two manifest files:
```bash
infra-diff diff old.yaml new.yaml
```

Compare directories:
```bash
infra-diff diff ./manifests/staging ./manifests/production
```

### Output Format

Changes are displayed with intuitive symbols:
- `+` Added resource
- `-` Removed resource
- `~` Modified resource with detailed change summary

Example output:
```
+ Deployment/frontend (namespace: default)
- Service/legacy-api (namespace: default)
~ Deployment/backend (namespace: default)
    replicas: 3 -> 5
    container.backend.image: "nginx:1.19" -> "nginx:1.21"
    container.sidecar.image: "envoy:1.0" -> "envoy:1.2"
```

### Advanced Options

#### Filter by Namespace
Only compare resources in a specific namespace:
```bash
infra-diff diff old.yaml new.yaml --namespace production
```

#### Filter by Kind
Focus on specific resource types:
```bash
infra-diff diff old.yaml new.yaml --focus Deployment,Service
```

Multiple kinds can be comma-separated.

#### Ignore Fields
Exclude specific fields from comparison using JSON Pointer syntax (RFC 6901):
```bash
infra-diff diff old.yaml new.yaml \
  --ignore /status \
  --ignore /metadata/managedFields \
  --ignore /metadata/annotations/kubectl.kubernetes.io~1last-applied-configuration
```

**Note**: The `~1` escape sequence represents `/` in JSON Pointer syntax. Use `~0` for `~`.

Common fields to ignore:
```bash
# Ignore all status fields
--ignore /status

# Ignore managed fields (added by kubectl)
--ignore /metadata/managedFields

# Ignore last-applied-configuration annotation
--ignore /metadata/annotations/kubectl.kubernetes.io~1last-applied-configuration

# Ignore generation field
--ignore /metadata/generation
```

#### View Raw Diff Operations
Show low-level structural changes:
```bash
infra-diff diff old.yaml new.yaml --raw
```

Output includes JSON Pointer operations:
```
~ Deployment/backend (namespace: default)
    replicas: 3 -> 5
    [raw] replace /spec/replicas : 3 -> 5
    [raw] replace /spec/template/spec/containers/0/image : "nginx:1.19" -> "nginx:1.21"
```

#### Fail on Changes (CI/CD)
Exit with code 1 if any changes are detected:
```bash
infra-diff diff old.yaml new.yaml --fail-on-change
```

This is useful in CI/CD pipelines to enforce that manifests haven't changed unexpectedly.

### Complete Examples

**Production deployment review**:
```bash
infra-diff diff ./k8s/staging ./k8s/production \
  --focus Deployment,Service,Ingress \
  --namespace production \
  --ignore /status \
  --ignore /metadata/managedFields
```

**ConfigMap change detection**:
```bash
infra-diff diff ./config-v1.yaml ./config-v2.yaml \
  --focus ConfigMap \
  --fail-on-change
```

**Security review (RBAC changes)**:
```bash
infra-diff diff old/ new/ \
  --focus Role,ClusterRole,RoleBinding,ClusterRoleBinding
```

## Supported Kubernetes Resources

### Fully Supported (Kind-Specific Summaries)

- **Workloads**: Deployment, StatefulSet, DaemonSet, Job, CronJob
  - Container images, replicas, environment variables, volumes, resource limits
- **Services**: Service
  - Type, ports, selectors, annotations
- **Networking**: Ingress
  - Rules, TLS configuration, ingress class
- **Configuration**: ConfigMap, Secret
  - Data keys (with value masking for secrets)
- **RBAC**: Role, ClusterRole, RoleBinding, ClusterRoleBinding
  - Rules, subjects, role references
- **Autoscaling**: HorizontalPodAutoscaler
  - Min/max replicas, metrics
- **Availability**: PodDisruptionBudget
  - Min available, max unavailable

### Generic Support

All other Kubernetes resources are supported with generic field-level diff summaries.

## How It Works

1. **Load**: Recursively loads YAML/JSON files from the specified paths
2. **Normalize**: Strips ignored fields and sorts object keys for consistent comparison
3. **Filter**: Applies namespace and kind filters if specified
4. **Match**: Pairs resources between old and new versions using `(apiVersion, kind, namespace, name)` as the identity key
5. **Diff**: Performs recursive JSON tree comparison using RFC 6901 JSON Pointers
6. **Summarize**: Extracts semantic changes using kind-specific logic
7. **Report**: Displays added, removed, and modified resources with human-readable summaries

## Configuration

### Default Ignored Fields

By default, no fields are ignored. However, you typically want to ignore:
- `/status` - Runtime status fields
- `/metadata/managedFields` - Server-side apply tracking
- `/metadata/generation` - Resource version tracking
- `/metadata/resourceVersion` - Internal Kubernetes versioning

### Custom Extractors

The tool uses kind-specific extractors to interpret changes. See:
- [src/summary/deployment.rs](src/summary/deployment.rs) - Workload changes (containers, replicas, etc.)
- [src/summary/service.rs](src/summary/service.rs) - Service changes
- [src/summary/mod.rs](src/summary/mod.rs) - Other resource types

## Development

### Prerequisites

- Rust 1.75+ (uses Rust 2024 edition)
- Cargo

### Build

```bash
cargo build
```

### Run Tests

```bash
cargo test
```

### Run with Debug Output

```bash
cargo run -- diff old.yaml new.yaml
```

### Project Structure

```
src/
├── main.rs          # Entry point and report rendering
├── cli.rs           # Command-line argument parsing
├── load.rs          # YAML/JSON loading and parsing
├── key.rs           # Kubernetes resource identity keys
├── normalize.rs     # Field normalization and sorting
├── matching.rs      # Resource matching between old/new
├── diff.rs          # Recursive JSON diff engine
└── summary/         # Kind-specific change extractors
    ├── mod.rs       # Summary dispatcher
    ├── deployment.rs # Workload summaries
    ├── service.rs   # Service summaries
    └── extract.rs   # Common extractor trait
```

## Use Cases

### CI/CD Integration

Validate that infrastructure changes match expectations:
```bash
# In your CI pipeline
infra-diff diff ./deploy/current ./deploy/proposed --fail-on-change
```

### GitOps Review

Review changes before applying to production:
```bash
infra-diff diff \
  <(git show main:k8s/deployment.yaml) \
  <(git show feature-branch:k8s/deployment.yaml)
```

### Helm/Kustomize Output Comparison

Compare rendered templates:
```bash
helm template myapp ./chart --values prod-old.yaml > old.yaml
helm template myapp ./chart --values prod-new.yaml > new.yaml
infra-diff diff old.yaml new.yaml
```

### Debugging Unexpected Changes

Find what changed when a deployment behaves differently:
```bash
kubectl get deployment myapp -o yaml > current.yaml
# Compare with your source manifests
infra-diff diff expected.yaml current.yaml
```

## Limitations

- Only supports YAML and JSON manifest formats
- Requires well-formed Kubernetes manifests with `apiVersion`, `kind`, and `metadata` fields
- Array element matching is position-based (not identity-based for complex objects)
- Custom Resource Definitions (CRDs) use generic diff summaries unless explicitly supported

## Comparison with Other Tools

| Tool | Strengths | Limitations |
|------|-----------|-------------|
| `kubectl diff` | Native Kubernetes integration | Verbose output, server-side comparison |
| `diff` / `vimdiff` | Universal text comparison | No semantic understanding, hard to read |
| `yq` / `jq` | Flexible querying | Manual scripting required |
| **infra-diff** | **Kubernetes-aware, human-readable, CI-friendly** | **Rust dependency** |

## Contributing

Contributions are welcome! Areas for improvement:
- Additional kind-specific extractors (PersistentVolumeClaim, NetworkPolicy, etc.)
- JSON output format support (partially implemented)
- Color-coded output
- Smart array matching (e.g., match containers by name, not position)
- Performance optimizations for large directories

## License

This project is not currently licensed. Please contact the author for usage permissions.

## Author

Created by [Your Name]

## Acknowledgments

Built with:
- [clap](https://github.com/clap-rs/clap) - Command-line argument parsing
- [serde](https://github.com/serde-rs/serde) - Serialization framework
- [serde_yaml](https://github.com/dtolnay/serde-yaml) - YAML support
- [color-eyre](https://github.com/eyre-rs/color-eyre) - Error reporting
- [walkdir](https://github.com/BurntSushi/walkdir) - Directory traversal
