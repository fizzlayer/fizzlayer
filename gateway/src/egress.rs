//! Keeps the hosted fleet from calling private addresses.
//!
//! The control plane only saves upstreams whose host resolved to a public
//! address, but a host's DNS can change after it is saved. Before fizz-agent
//! hands a fleet document to agentgateway, and again on every poll, it resolves
//! each remote target and leaves out any whose host now reaches loopback,
//! private, link-local or other non-public addresses. A host that cannot be
//! resolved is left out too. Only the shared fleet is filtered: a self-hosted
//! gateway may point at servers on its own network on purpose.

use std::collections::HashMap;
use std::time::Duration;

use serde_json::Value;
use url::{Host, Url};

use crate::net::public_ip;

const LOOKUP_TIMEOUT: Duration = Duration::from_secs(3);

/// The document with non-public targets removed, and how many were removed.
/// The error is a static phrase and does not quote the document.
pub async fn drop_private_targets(text: &str) -> Result<(String, usize), &'static str> {
    let mut value: Value =
        serde_saphyr::from_str(text).map_err(|_| "config YAML could not be parsed")?;
    let mut verdicts: HashMap<String, bool> = HashMap::new();
    let mut dropped = 0;
    for targets in target_lists(&mut value) {
        let mut keep = Vec::with_capacity(targets.len());
        for target in targets.drain(..) {
            if target_public(&target, &mut verdicts).await {
                keep.push(target);
            } else {
                dropped += 1;
            }
        }
        *targets = keep;
    }
    if dropped == 0 {
        return Ok((text.to_string(), 0));
    }
    let out = serde_saphyr::to_string(&value).map_err(|_| "config was rejected")?;
    Ok((out, dropped))
}

fn target_lists(value: &mut Value) -> Vec<&mut Vec<Value>> {
    let mut lists = Vec::new();
    for bind in array_mut(value.get_mut("binds")) {
        for listener in array_mut(bind.get_mut("listeners")) {
            for route in array_mut(listener.get_mut("routes")) {
                for backend in array_mut(route.get_mut("backends")) {
                    if let Some(Value::Array(targets)) = backend.pointer_mut("/mcp/targets") {
                        lists.push(targets);
                    }
                }
            }
        }
    }
    lists
}

fn array_mut(value: Option<&mut Value>) -> std::slice::IterMut<'_, Value> {
    match value {
        Some(Value::Array(items)) => items.iter_mut(),
        _ => [].iter_mut(),
    }
}

async fn target_public(target: &Value, verdicts: &mut HashMap<String, bool>) -> bool {
    let host = ["mcp", "sse"]
        .into_iter()
        .find_map(|kind| target.pointer(&format!("/{kind}/host")))
        .and_then(Value::as_str);
    // The fleet validator already refuses stdio; anything without a remote
    // host here is not something this filter can vouch for.
    let Some(raw) = host else {
        return false;
    };
    if let Some(verdict) = verdicts.get(raw) {
        return *verdict;
    }
    let verdict = url_public(raw).await;
    verdicts.insert(raw.to_string(), verdict);
    verdict
}

/// True when every address the URL's host resolves to is public.
pub async fn url_public(raw: &str) -> bool {
    let Ok(url) = Url::parse(raw) else {
        return false;
    };
    let Some(port) = url.port_or_known_default() else {
        return false;
    };
    match url.host() {
        Some(Host::Ipv4(ip)) => public_ip(ip.into()),
        Some(Host::Ipv6(ip)) => public_ip(ip.into()),
        Some(Host::Domain(domain)) => {
            let lookup = tokio::net::lookup_host((domain, port));
            match tokio::time::timeout(LOOKUP_TIMEOUT, lookup).await {
                Ok(Ok(addrs)) => {
                    let addrs: Vec<_> = addrs.collect();
                    !addrs.is_empty() && addrs.iter().all(|addr| public_ip(addr.ip()))
                }
                _ => false,
            }
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fleet(hosts: &[&str]) -> String {
        let targets: Vec<Value> = hosts
            .iter()
            .enumerate()
            .map(|(i, host)| serde_json::json!({"name": format!("s{i}"), "mcp": {"host": host}}))
            .collect();
        let doc = serde_json::json!({
            "binds": [{"port": 3000, "listeners": [{"routes": [
                {"name": "health", "backends": []},
                {"name": "g1", "backends": [{"mcp": {"targets": targets}}]}
            ]}]}]
        });
        serde_saphyr::to_string(&doc).unwrap()
    }

    fn names(text: &str) -> Vec<String> {
        let value: Value = serde_saphyr::from_str(text).unwrap();
        value
            .pointer("/binds/0/listeners/0/routes/1/backends/0/mcp/targets")
            .and_then(Value::as_array)
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect()
    }

    #[tokio::test]
    async fn private_and_loopback_targets_are_left_out() {
        let text = fleet(&[
            "https://8.8.8.8/mcp",
            "http://127.0.0.1:15000/config_dump",
            "http://10.0.0.5/mcp",
            "http://[::1]:9001",
            "http://169.254.169.254/latest",
            "http://localhost:9001",
            "https://[2606:4700:4700::1111]/mcp",
        ]);
        let (out, dropped) = drop_private_targets(&text).await.unwrap();
        assert_eq!(dropped, 5);
        assert_eq!(names(&out), ["s0", "s6"]);
    }

    #[tokio::test]
    async fn a_clean_document_is_returned_unchanged() {
        let text = fleet(&["https://8.8.8.8/mcp"]);
        let (out, dropped) = drop_private_targets(&text).await.unwrap();
        assert_eq!(dropped, 0);
        assert_eq!(out, text);
    }

    #[tokio::test]
    async fn unusable_hosts_fail_closed() {
        assert!(!url_public("not a url").await);
        assert!(!url_public("http://does-not-resolve.invalid/mcp").await);
        assert!(!url_public("http://[::ffff:127.0.0.1]/").await);
    }
}
