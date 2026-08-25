# Kubernetes termo addon

A Kubernetes-focused termo extension panel for cluster/namespace/object workflows.

## What it does

- Discovers termo scripts whose name/path looks Kubernetes-related (`kubernetes/`, `k8s/`, `kube/`, `cluster`, or `kubectl`).
- Lets you choose a cluster/profile script in the UI.
- Lets you choose a default namespace or all namespaces.
- Lets you choose common Kubernetes object kinds, including `all`.
- Runs browse, describe/inspect, and YAML commands through termo's terminal host API so output stays visible and interactive.
- Guards secret YAML output behind an explicit toggle.

## Profile scripts

Create one sourceable termo script per cluster/context, for example:

```sh
# scripts/kubernetes/prod.sh
export KUBECONFIG="$HOME/.kube/prod"
kubectl config use-context prod
```

The addon sources the selected script inside the same shell command as `kubectl`, e.g.

```sh
. '/path/to/scripts/kubernetes/prod.sh'; kubectl -n 'default' get pods -o wide
```

This means scripts can set `KUBECONFIG`, `AWS_PROFILE`, cloud-auth environment variables, or switch context before the command runs.

## Current host API constraint

The current termo extension host API can send `terminal.runCommand` requests and can list script metadata. It does not yet expose a generic command-with-stdout request that accepts arbitrary arguments, so this addon opens kubectl output in a terminal rather than rendering live Kubernetes object rows inside the panel. The panel still provides the Lens-style workflow controls: profile, namespace scope, object kind, get, inspect, and YAML.
