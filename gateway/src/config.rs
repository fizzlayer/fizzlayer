//! Render a workspace's MCP servers into agentgateway local config.
//! The file is replaced atomically so the proxy's file watch can reload it.
//! Upstream credentials are not rendered: a server that needs a key fails closed
//! instead of copying ciphertext or a placeholder into the YAML.

use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::Serialize;
use url::Url;
use uuid::Uuid;

use crate::error::{GatewayError, GatewayResult};
use crate::jwt::ISSUER;
use crate::pin;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Shared,
    Dedicated,
    SelfHost,
}

impl Mode {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "shared" => Some(Self::Shared),
            "dedicated" => Some(Self::Dedicated),
            "selfhost" => Some(Self::SelfHost),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transport {
    Http,
    Sse,
    Stdio,
}

impl Transport {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "http" => Some(Self::Http),
            "sse" => Some(Self::Sse),
            "stdio" => Some(Self::Stdio),
            _ => None,
        }
    }
}

/// How `render_yaml` treats upstream credentials.
///
/// `Refuse` is the local `fizz-config` path: a server that needs a key is an
/// error, and nothing secret is written. `Omit` is the dashboard preview.
/// `Embed` is the registration-token config pull, which is the only path that
/// writes `backendAuth`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CredentialMode {
    Refuse,
    Omit,
    Embed,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ServerSpec {
    pub name: String,
    pub transport: Transport,
    pub url_or_cmd: String,
    pub command_args: Vec<String>,
    pub auth_kind: String,
    /// Plaintext upstream credential. Only `CredentialMode::Embed` can write it.
    pub credential: Option<String>,
}

impl fmt::Debug for ServerSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServerSpec")
            .field("name", &self.name)
            .field("transport", &self.transport)
            .field("url_or_cmd", &self.url_or_cmd)
            .field("command_args", &self.command_args)
            .field("auth_kind", &self.auth_kind)
            .field(
                "credential",
                &self.credential.as_ref().map(|_| "[redacted]"),
            )
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewaySpec {
    pub gateway_id: Uuid,
    pub workspace_id: Uuid,
    pub mode: Mode,
    pub public_url: String,
    pub listen_port: u16,
    pub config_revision: i64,
    pub ag_version: Option<String>,
    pub guard_host: String,
    pub jwks_file: String,
    /// When set, `jwtAuth.jwks.url` is emitted instead of `jwks.file`.
    pub jwks_url: Option<String>,
    pub credential_mode: CredentialMode,
    pub servers: Vec<ServerSpec>,
    /// Shared-fleet request budget for this gateway. Zero omits `localRateLimit`.
    /// Single-gateway renders ignore it.
    pub requests_per_minute: u32,
}

pub fn render_yaml(spec: &GatewaySpec) -> GatewayResult<String> {
    validate_public_url(&spec.public_url)?;
    if spec.guard_host.is_empty() || spec.guard_host.contains([' ', '\n', '/']) {
        return Err(GatewayError::message("guard host is not usable"));
    }
    let jwks = jwks_source(spec)?;
    let targets = spec
        .servers
        .iter()
        .map(|server| target(spec.mode, server, spec.credential_mode))
        .collect::<GatewayResult<Vec<_>>>()?;

    let gateway_expr = format!("'{}'", spec.gateway_id);
    let mut metadata = BTreeMap::new();
    metadata.insert("gateway".to_string(), gateway_expr);
    metadata.insert("jti".to_string(), "jwt.jti".to_string());
    metadata.insert("sub".to_string(), "jwt.sub".to_string());
    metadata.insert("ws".to_string(), "jwt.ws".to_string());

    let mut methods = BTreeMap::new();
    // tools/list filtering is a response-phase mutation. Request-phase
    // mutations on list methods are discarded by agentgateway.
    methods.insert("tools/call".to_string(), "request".to_string());
    methods.insert("tools/list".to_string(), "response".to_string());

    let document = Document {
        config: StaticConfig {
            admin_addr: "127.0.0.1:15000".to_string(),
            session: SessionConfig {
                key: "disabled".to_string(),
            },
        },
        mcp: McpRoot {
            port: spec.listen_port,
            stateful_mode: "stateless".to_string(),
            // With several servers, agentgateway names each tool
            // `{server}_{tool}`. fizz-guard reads that prefix to pin the tool
            // to its server. `never` left the names bare, so with more than one
            // server the guard could not attribute a tool and hid every one.
            prefix_mode: "conditional".to_string(),
            policies: Policies {
                cors: Cors {
                    allow_origins: vec!["*".to_string()],
                    allow_headers: vec!["*".to_string()],
                    expose_headers: vec!["Mcp-Session-Id".to_string()],
                },
                jwt_auth: JwtAuth {
                    mode: "strict".to_string(),
                    issuer: ISSUER.to_string(),
                    audiences: vec![spec.public_url.clone()],
                    jwks,
                },
                authorization: token_binding(spec),
                mcp_guardrails: Guardrails {
                    processors: vec![Processor {
                        kind: "remote".to_string(),
                        host: spec.guard_host.clone(),
                        failure_mode: "failClosed".to_string(),
                        methods,
                        metadata,
                        request_headers: HeaderFilter {
                            disallowed: vec!["authorization".to_string(), "cookie".to_string()],
                        },
                    }],
                },
            },
            targets,
        },
    };
    let body = serde_saphyr::to_string(&document)
        .map_err(|_| GatewayError::message("config encoding failed"))?;
    if body.contains("PRIVATE KEY") || body.contains("BEGIN ") {
        return Err(GatewayError::message("config encoding failed"));
    }
    if spec.credential_mode != CredentialMode::Embed {
        for server in &spec.servers {
            if let Some(secret) = &server.credential {
                if !secret.is_empty() && body.contains(secret.as_str()) {
                    return Err(GatewayError::message("config encoding failed"));
                }
            }
        }
    }
    let header = format!(
        "# Generated by fizz-config for Fizzlayer. Do not edit.\n\
         # Data plane: unmodified agentgateway {version} ({image}).\n\
         # Attribution: gateway/NOTICE. The proxy hot-reloads this file.\n\
         # gateway_id: {gateway}\n\
         # workspace_id: {workspace}\n\
         # config_revision: {revision}\n\
         # recorded_ag_version: {recorded}\n",
        version = pin::version(),
        image = pin::image_ref(),
        gateway = spec.gateway_id,
        workspace = spec.workspace_id,
        revision = spec.config_revision,
        recorded = spec.ag_version.as_deref().unwrap_or("unset"),
    );
    Ok(format!("{header}{body}"))
}

/// A fleet document and the gateways it left out.
#[derive(Debug)]
pub struct FleetRender {
    pub yaml: String,
    pub skipped: Vec<SkippedGateway>,
}

/// A gateway that could not be routed. The rest of the fleet is still rendered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedGateway {
    pub gateway_id: Uuid,
    pub reason: String,
}

/// One agentgateway process, one route per shared gateway.
///
/// Each route matches the path of that gateway's public URL, checks `jwtAuth`
/// against that URL as the audience, and attaches only that gateway's targets.
/// A gateway that cannot be routed (not shared, an unusable URL, a stdio or
/// otherwise unusable server) is skipped and reported, so one bad row does not
/// hold back every other gateway's config. When two gateways resolve to the
/// same path, the one whose canonical `/w/<id>/mcp` path it is keeps it and the
/// others are skipped; if none owns it, all of them are.
pub fn render_fleet_yaml(specs: &[GatewaySpec], listen_port: u16) -> GatewayResult<FleetRender> {
    if !(1..=65535).contains(&listen_port) {
        return Err(GatewayError::message("fleet listen port is not usable"));
    }
    let mut skipped = Vec::new();
    let mut claims = BTreeMap::<String, Vec<(&GatewaySpec, bool)>>::new();
    for spec in specs {
        let path = if spec.mode == Mode::Shared {
            fleet_path(&spec.public_url)
        } else {
            Err(GatewayError::message(
                "fleet config only includes shared gateways",
            ))
        };
        match path {
            Ok(path) => {
                let owns = path == format!("/w/{}/mcp", spec.gateway_id);
                claims.entry(path).or_default().push((spec, owns));
            }
            Err(err) => skipped.push(skip(spec, &err)),
        }
    }
    let mut routes = Vec::with_capacity(specs.len().saturating_add(1));
    routes.push(health_route());
    let mut rendered = Vec::with_capacity(specs.len());
    for (path, claimants) in &claims {
        let owner = if claimants.len() == 1 {
            Some(claimants[0].0)
        } else {
            claimants
                .iter()
                .find(|(_, owns)| *owns)
                .map(|(spec, _)| *spec)
        };
        for (spec, _) in claimants {
            if owner.is_some_and(|owner| owner.gateway_id == spec.gateway_id) {
                match fleet_route(spec, path) {
                    Ok(route) => {
                        routes.push(route);
                        rendered.push(*spec);
                    }
                    Err(err) => skipped.push(skip(spec, &err)),
                }
            } else {
                let err = GatewayError::message("fleet config has a duplicate path");
                skipped.push(skip(spec, &err));
            }
        }
    }
    let document = FleetDocument {
        config: StaticConfig {
            admin_addr: "127.0.0.1:15000".to_string(),
            session: SessionConfig {
                key: "disabled".to_string(),
            },
        },
        binds: vec![Bind {
            port: listen_port,
            listeners: vec![Listener { routes }],
        }],
    };
    let body = serde_saphyr::to_string(&document)
        .map_err(|_| GatewayError::message("config encoding failed"))?;
    if body.contains("PRIVATE KEY") || body.contains("BEGIN ") {
        return Err(GatewayError::message("config encoding failed"));
    }
    for spec in &rendered {
        if spec.credential_mode == CredentialMode::Embed {
            continue;
        }
        for server in &spec.servers {
            if let Some(secret) = &server.credential {
                if !secret.is_empty() && body.contains(secret.as_str()) {
                    return Err(GatewayError::message("config encoding failed"));
                }
            }
        }
    }
    let header = format!(
        "# Generated by fizz-config for the Fizzlayer shared fleet. Do not edit.\n\
         # Data plane: unmodified agentgateway {version} ({image}).\n\
         # Attribution: gateway/NOTICE. The proxy hot-reloads this file.\n\
         # fleet_gateways: {count}\n",
        version = pin::version(),
        image = pin::image_ref(),
        count = rendered.len(),
    );
    Ok(FleetRender {
        yaml: format!("{header}{body}"),
        skipped,
    })
}

fn skip(spec: &GatewaySpec, err: &GatewayError) -> SkippedGateway {
    SkippedGateway {
        gateway_id: spec.gateway_id,
        reason: err.to_string(),
    }
}

/// Replace the single bind port after a fleet document has been validated.
/// The hosted process listens on the platform `PORT`, which the control plane
/// does not know.
pub fn set_bind_port(text: &str, port: u16) -> Result<String, &'static str> {
    if !(1..=65535).contains(&port) {
        return Err("config was rejected");
    }
    let mut value: serde_json::Value =
        serde_saphyr::from_str(text).map_err(|_| "config YAML could not be parsed")?;
    let Some(slot) = value.pointer_mut("/binds/0/port") else {
        return Err("config was rejected");
    };
    *slot = serde_json::Value::from(port);
    serde_saphyr::to_string(&value).map_err(|_| "config was rejected")
}

fn fleet_path(public_url: &str) -> GatewayResult<String> {
    let url = Url::parse(public_url)
        .map_err(|_| GatewayError::message("gateway public url is not usable"))?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
    {
        return Err(GatewayError::message("gateway public url is not usable"));
    }
    let path = url.path().trim_end_matches('/').to_string();
    if path.len() < 2
        || path.len() > 200
        || !path.starts_with('/')
        || path.contains("//")
        || path.split('/').any(|part| part == "." || part == "..")
    {
        return Err(GatewayError::message("gateway public url is not usable"));
    }
    Ok(path)
}

fn fleet_route(spec: &GatewaySpec, path: &str) -> GatewayResult<FleetRoute> {
    if spec.guard_host.is_empty() || spec.guard_host.contains([' ', '\n', '/']) {
        return Err(GatewayError::message("guard host is not usable"));
    }
    let jwks = jwks_source(spec)?;
    let targets = spec
        .servers
        .iter()
        .map(|server| target(spec.mode, server, spec.credential_mode))
        .collect::<GatewayResult<Vec<_>>>()?;
    let gateway_expr = format!("'{}'", spec.gateway_id);
    let mut metadata = BTreeMap::new();
    metadata.insert("gateway".to_string(), gateway_expr);
    metadata.insert("jti".to_string(), "jwt.jti".to_string());
    metadata.insert("sub".to_string(), "jwt.sub".to_string());
    metadata.insert("ws".to_string(), "jwt.ws".to_string());
    metadata.insert("aud".to_string(), "jwt.aud".to_string());
    let mut methods = BTreeMap::new();
    methods.insert("tools/call".to_string(), "request".to_string());
    methods.insert("tools/list".to_string(), "response".to_string());
    let rate = (spec.requests_per_minute > 0).then(|| {
        vec![RateLimit {
            max_tokens: spec.requests_per_minute,
            tokens_per_fill: spec.requests_per_minute,
            fill_interval: "60s".to_string(),
            kind: "requests".to_string(),
        }]
    });
    let name = format!("g{}", spec.gateway_id.simple());
    Ok(FleetRoute {
        name,
        matches: vec![PathMatch {
            path: ExactPath {
                exact: path.to_string(),
            },
        }],
        policies: FleetPolicies {
            cors: Some(Cors {
                allow_origins: vec!["*".to_string()],
                allow_headers: vec!["*".to_string()],
                expose_headers: vec!["Mcp-Session-Id".to_string()],
            }),
            jwt_auth: Some(JwtAuth {
                mode: "strict".to_string(),
                issuer: ISSUER.to_string(),
                audiences: vec![spec.public_url.clone()],
                jwks,
            }),
            authorization: Some(token_binding(spec)),
            local_rate_limit: rate,
            mcp_guardrails: Some(Guardrails {
                processors: vec![Processor {
                    kind: "remote".to_string(),
                    host: spec.guard_host.clone(),
                    failure_mode: "failClosed".to_string(),
                    methods,
                    metadata,
                    request_headers: HeaderFilter {
                        disallowed: vec!["authorization".to_string(), "cookie".to_string()],
                    },
                }],
            }),
            direct_response: None,
        },
        backends: vec![FleetBackend {
            mcp: Some(McpBackend {
                stateful_mode: "stateless".to_string(),
                prefix_mode: "conditional".to_string(),
                targets,
            }),
        }],
    })
}

fn health_route() -> FleetRoute {
    FleetRoute {
        name: "health".to_string(),
        matches: vec![PathMatch {
            path: ExactPath {
                exact: "/health".to_string(),
            },
        }],
        policies: FleetPolicies {
            cors: None,
            jwt_auth: None,
            authorization: None,
            local_rate_limit: None,
            mcp_guardrails: None,
            direct_response: Some(DirectResponse {
                status: 200,
                body: b"ok".to_vec(),
            }),
        },
        backends: Vec::new(),
    }
}

/// Every request on a gateway's route, whatever its MCP method, must carry a
/// token minted for this gateway and its workspace. `jwtAuth` checks issuer,
/// audience, and expiry; fizz-guard sees only the methods in `methods`.
/// Tokens minted before the `gw` claim existed are accepted on their own
/// workspace's gateways until they expire (30 days at most).
fn token_binding(spec: &GatewaySpec) -> Authorization {
    Authorization {
        rules: vec![Rule {
            require: format!(
                "jwt.ws == '{workspace}' && (!has(jwt.gw) || jwt.gw == '{gateway}')",
                workspace = spec.workspace_id,
                gateway = spec.gateway_id,
            ),
        }],
    }
}

fn jwks_source(spec: &GatewaySpec) -> GatewayResult<JwksSource> {
    if let Some(url) = &spec.jwks_url {
        if !jwks_url_ok(url) {
            return Err(GatewayError::message("jwks url is not usable"));
        }
        return Ok(JwksSource {
            file: None,
            url: Some(url.clone()),
        });
    }
    if spec.jwks_file.is_empty() || spec.jwks_file.contains('\n') {
        return Err(GatewayError::message("jwks path is not usable"));
    }
    Ok(JwksSource {
        file: Some(spec.jwks_file.clone()),
        url: None,
    })
}

fn jwks_url_ok(raw: &str) -> bool {
    let Ok(url) = Url::parse(raw) else {
        return false;
    };
    url.username().is_empty()
        && url.password().is_none()
        && matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some()
        && !raw.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn target(mode: Mode, server: &ServerSpec, credentials: CredentialMode) -> GatewayResult<Target> {
    let policies = backend_auth(server, credentials)?;
    match server.transport {
        Transport::Stdio if mode == Mode::Shared => Err(GatewayError::message(format!(
            "server {} is stdio, which a shared gateway does not run",
            server.name
        ))),
        Transport::Stdio => {
            if !command_ok(&server.url_or_cmd) || server.command_args.iter().any(|arg| !arg_ok(arg))
            {
                return Err(GatewayError::message(format!(
                    "server {} has an unusable command",
                    server.name
                )));
            }
            Ok(Target {
                name: server.name.clone(),
                mcp: None,
                sse: None,
                stdio: Some(StdioTarget {
                    cmd: server.url_or_cmd.clone(),
                    args: server.command_args.clone(),
                }),
                policies: None,
            })
        }
        Transport::Http => Ok(Target {
            name: server.name.clone(),
            mcp: Some(RemoteTarget {
                host: remote_url(&server.url_or_cmd, &server.name)?,
            }),
            sse: None,
            stdio: None,
            policies,
        }),
        Transport::Sse => Ok(Target {
            name: server.name.clone(),
            mcp: None,
            sse: Some(RemoteTarget {
                host: remote_url(&server.url_or_cmd, &server.name)?,
            }),
            stdio: None,
            policies,
        }),
    }
}

fn backend_auth(
    server: &ServerSpec,
    credentials: CredentialMode,
) -> GatewayResult<Option<TargetPolicies>> {
    if server.auth_kind == "none" {
        return Ok(None);
    }
    if credentials == CredentialMode::Refuse {
        return Err(GatewayError::message(format!(
            "server {} needs upstream credentials, which this renderer does not write",
            server.name
        )));
    }
    if credentials == CredentialMode::Omit {
        return Ok(None);
    }
    if server.transport == Transport::Stdio {
        return Err(GatewayError::message(format!(
            "server {} cannot attach backend auth to stdio",
            server.name
        )));
    }
    match server.auth_kind.as_str() {
        "passthrough" => Ok(Some(TargetPolicies {
            backend_auth: BackendAuth {
                key: None,
                passthrough: Some(Empty {}),
            },
        })),
        "key" => {
            let Some(value) = server.credential.as_deref() else {
                return Err(GatewayError::message(format!(
                    "server {} is missing the credential this render was asked to embed",
                    server.name
                )));
            };
            if !credential_ok(value) {
                return Err(GatewayError::message(format!(
                    "server {} has an unusable credential",
                    server.name
                )));
            }
            Ok(Some(TargetPolicies {
                backend_auth: BackendAuth {
                    key: Some(BackendKey {
                        value: value.to_string(),
                    }),
                    passthrough: None,
                },
            }))
        }
        _ => Err(GatewayError::message(format!(
            "server {} needs upstream credentials, which this renderer does not write",
            server.name
        ))),
    }
}

fn credential_ok(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 4096
        && !value.chars().any(char::is_control)
        && !value.contains("BEGIN ")
        && !value.contains("PRIVATE KEY")
}

fn remote_url(raw: &str, name: &str) -> GatewayResult<String> {
    let url = Url::parse(raw)
        .map_err(|_| GatewayError::message(format!("server {name} has an unusable url")))?;
    if url.username() != "" || url.password().is_some() {
        return Err(GatewayError::message(format!(
            "server {name} has an unusable url"
        )));
    }
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(GatewayError::message(format!(
            "server {name} has an unusable url"
        )));
    }
    Ok(url.to_string().trim_end_matches('/').to_string())
}

fn validate_public_url(raw: &str) -> GatewayResult<()> {
    let url =
        Url::parse(raw).map_err(|_| GatewayError::message("gateway public url is not usable"))?;
    if url.username() != "" || url.password().is_some() || !matches!(url.scheme(), "http" | "https")
    {
        return Err(GatewayError::message("gateway public url is not usable"));
    }
    Ok(())
}

fn command_ok(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 200
        && !value.contains([' ', '\n', '\r', '\t'])
        && !value.chars().any(char::is_control)
}

fn arg_ok(value: &str) -> bool {
    value.len() <= 200 && !value.chars().any(char::is_control)
}

/// Write `contents` only when the file would change, via a temp file and rename.
pub fn write_if_changed(path: &Path, contents: &str) -> GatewayResult<bool> {
    if let Ok(current) = fs::read_to_string(path) {
        if current == contents {
            return Ok(false);
        }
    }
    write_public(path, contents.as_bytes())?;
    Ok(true)
}

pub fn write_public(path: &Path, bytes: &[u8]) -> GatewayResult<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|_| GatewayError::message("config directory could not be created"))?;
    }
    let tmp = sibling_tmp(path);
    {
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o644);
        }
        let mut file = options
            .open(&tmp)
            .map_err(|_| GatewayError::message("config file could not be written"))?;
        file.write_all(bytes)
            .map_err(|_| GatewayError::message("config file could not be written"))?;
        file.sync_all()
            .map_err(|_| GatewayError::message("config file could not be written"))?;
    }
    fs::rename(&tmp, path)
        .map_err(|_| GatewayError::message("config file could not be written"))?;
    Ok(())
}

fn sibling_tmp(path: &Path) -> PathBuf {
    let mut tmp = path.to_path_buf();
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("config");
    tmp.set_file_name(format!(".{name}.tmp"));
    tmp
}

#[derive(Serialize)]
struct Document {
    config: StaticConfig,
    mcp: McpRoot,
}

#[derive(Serialize)]
struct StaticConfig {
    #[serde(rename = "adminAddr")]
    admin_addr: String,
    session: SessionConfig,
}

#[derive(Serialize)]
struct SessionConfig {
    key: String,
}

#[derive(Serialize)]
struct McpRoot {
    port: u16,
    #[serde(rename = "statefulMode")]
    stateful_mode: String,
    #[serde(rename = "prefixMode")]
    prefix_mode: String,
    policies: Policies,
    targets: Vec<Target>,
}

#[derive(Serialize)]
struct Policies {
    cors: Cors,
    #[serde(rename = "jwtAuth")]
    jwt_auth: JwtAuth,
    authorization: Authorization,
    #[serde(rename = "mcpGuardrails")]
    mcp_guardrails: Guardrails,
}

#[derive(Serialize)]
struct Authorization {
    rules: Vec<Rule>,
}

#[derive(Serialize)]
struct Rule {
    require: String,
}

#[derive(Serialize)]
struct Cors {
    #[serde(rename = "allowOrigins")]
    allow_origins: Vec<String>,
    #[serde(rename = "allowHeaders")]
    allow_headers: Vec<String>,
    #[serde(rename = "exposeHeaders")]
    expose_headers: Vec<String>,
}

#[derive(Serialize)]
struct JwtAuth {
    mode: String,
    issuer: String,
    audiences: Vec<String>,
    jwks: JwksSource,
}

#[derive(Serialize)]
struct JwksSource {
    #[serde(skip_serializing_if = "Option::is_none")]
    file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
}

#[derive(Serialize)]
struct Guardrails {
    processors: Vec<Processor>,
}

#[derive(Serialize)]
struct Processor {
    kind: String,
    host: String,
    #[serde(rename = "failureMode")]
    failure_mode: String,
    methods: BTreeMap<String, String>,
    metadata: BTreeMap<String, String>,
    #[serde(rename = "requestHeaders")]
    request_headers: HeaderFilter,
}

#[derive(Serialize)]
struct HeaderFilter {
    disallowed: Vec<String>,
}

#[derive(Serialize)]
struct Target {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    mcp: Option<RemoteTarget>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sse: Option<RemoteTarget>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stdio: Option<StdioTarget>,
    #[serde(skip_serializing_if = "Option::is_none")]
    policies: Option<TargetPolicies>,
}

#[derive(Serialize)]
struct TargetPolicies {
    #[serde(rename = "backendAuth")]
    backend_auth: BackendAuth,
}

#[derive(Serialize)]
struct BackendAuth {
    #[serde(skip_serializing_if = "Option::is_none")]
    key: Option<BackendKey>,
    #[serde(skip_serializing_if = "Option::is_none")]
    passthrough: Option<Empty>,
}

#[derive(Serialize)]
struct BackendKey {
    value: String,
}

#[derive(Serialize)]
struct Empty {}

#[derive(Serialize)]
struct RemoteTarget {
    host: String,
}

#[derive(Serialize)]
struct StdioTarget {
    cmd: String,
    args: Vec<String>,
}

#[derive(Serialize)]
struct FleetDocument {
    config: StaticConfig,
    binds: Vec<Bind>,
}

#[derive(Serialize)]
struct Bind {
    port: u16,
    listeners: Vec<Listener>,
}

#[derive(Serialize)]
struct Listener {
    routes: Vec<FleetRoute>,
}

#[derive(Serialize)]
struct FleetRoute {
    name: String,
    matches: Vec<PathMatch>,
    policies: FleetPolicies,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    backends: Vec<FleetBackend>,
}

#[derive(Serialize)]
struct PathMatch {
    path: ExactPath,
}

#[derive(Serialize)]
struct ExactPath {
    exact: String,
}

#[derive(Serialize)]
struct FleetPolicies {
    #[serde(skip_serializing_if = "Option::is_none")]
    cors: Option<Cors>,
    #[serde(rename = "jwtAuth", skip_serializing_if = "Option::is_none")]
    jwt_auth: Option<JwtAuth>,
    #[serde(skip_serializing_if = "Option::is_none")]
    authorization: Option<Authorization>,
    #[serde(rename = "localRateLimit", skip_serializing_if = "Option::is_none")]
    local_rate_limit: Option<Vec<RateLimit>>,
    #[serde(rename = "mcpGuardrails", skip_serializing_if = "Option::is_none")]
    mcp_guardrails: Option<Guardrails>,
    #[serde(rename = "directResponse", skip_serializing_if = "Option::is_none")]
    direct_response: Option<DirectResponse>,
}

#[derive(Serialize)]
struct RateLimit {
    #[serde(rename = "maxTokens")]
    max_tokens: u32,
    #[serde(rename = "tokensPerFill")]
    tokens_per_fill: u32,
    #[serde(rename = "fillInterval")]
    fill_interval: String,
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Serialize)]
struct DirectResponse {
    status: u16,
    body: Vec<u8>,
}

#[derive(Serialize)]
struct FleetBackend {
    mcp: Option<McpBackend>,
}

#[derive(Serialize)]
struct McpBackend {
    #[serde(rename = "statefulMode")]
    stateful_mode: String,
    #[serde(rename = "prefixMode")]
    prefix_mode: String,
    targets: Vec<Target>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(mode: Mode, servers: Vec<ServerSpec>) -> GatewaySpec {
        GatewaySpec {
            gateway_id: Uuid::parse_str("22222222-2222-4222-8222-222222222222").unwrap(),
            workspace_id: Uuid::parse_str("11111111-1111-4111-8111-111111111111").unwrap(),
            mode,
            public_url: "http://agentgateway:3000/mcp".to_string(),
            listen_port: 3000,
            config_revision: 3,
            ag_version: Some("1.7.0".to_string()),
            guard_host: "fizz-guard:9001".to_string(),
            jwks_file: "/config/jwks.json".to_string(),
            jwks_url: None,
            credential_mode: CredentialMode::Refuse,
            servers,
            requests_per_minute: 0,
        }
    }

    fn fleet_spec(id: &str, url: &str, servers: Vec<ServerSpec>, rpm: u32) -> GatewaySpec {
        let mut spec = spec(Mode::Shared, servers);
        spec.gateway_id = Uuid::parse_str(id).unwrap();
        spec.public_url = url.to_string();
        spec.requests_per_minute = rpm;
        spec.jwks_url = Some("https://fizzlayer.com/api/gateway/jwks".to_string());
        spec
    }

    fn http_server() -> ServerSpec {
        ServerSpec {
            name: "sample".to_string(),
            transport: Transport::Http,
            url_or_cmd: "http://sample-mcp:8080/mcp".to_string(),
            command_args: vec![],
            auth_kind: "none".to_string(),
            credential: None,
        }
    }

    #[test]
    fn rendered_yaml_matches_the_v1_7_shape() {
        let yaml = render_yaml(&spec(Mode::Shared, vec![http_server()])).unwrap();
        assert!(yaml.contains("unmodified agentgateway 1.7.0"));
        assert!(yaml.contains("config_revision: 3"));
        assert!(!yaml.contains("PRIVATE"));
        let value: serde_json::Value = serde_saphyr::from_str(&yaml).unwrap();
        assert_eq!(value["config"]["session"]["key"].as_str(), Some("disabled"));
        assert_eq!(
            value["config"]["adminAddr"].as_str(),
            Some("127.0.0.1:15000")
        );
        assert_eq!(value["mcp"]["statefulMode"].as_str(), Some("stateless"));
        assert_eq!(value["mcp"]["prefixMode"].as_str(), Some("conditional"));
        assert_eq!(value["mcp"]["port"].as_u64(), Some(3000));
        assert_eq!(
            value["mcp"]["policies"]["jwtAuth"]["issuer"].as_str(),
            Some("fizzlayer")
        );
        assert_eq!(
            value["mcp"]["policies"]["jwtAuth"]["mode"].as_str(),
            Some("strict")
        );
        assert_eq!(
            value["mcp"]["policies"]["jwtAuth"]["audiences"][0].as_str(),
            Some("http://agentgateway:3000/mcp")
        );
        let processor = &value["mcp"]["policies"]["mcpGuardrails"]["processors"][0];
        assert_eq!(processor["kind"].as_str(), Some("remote"));
        assert_eq!(processor["failureMode"].as_str(), Some("failClosed"));
        assert_eq!(processor["host"].as_str(), Some("fizz-guard:9001"));
        assert_eq!(processor["methods"]["tools/call"].as_str(), Some("request"));
        assert_eq!(
            processor["methods"]["tools/list"].as_str(),
            Some("response")
        );
        assert_eq!(processor["metadata"]["sub"].as_str(), Some("jwt.sub"));
        assert_eq!(
            value["mcp"]["policies"]["authorization"]["rules"][0]["require"].as_str(),
            Some(
                "jwt.ws == '11111111-1111-4111-8111-111111111111' && \
                 (!has(jwt.gw) || jwt.gw == '22222222-2222-4222-8222-222222222222')"
            )
        );
        assert_eq!(
            processor["metadata"]["gateway"].as_str(),
            Some("'22222222-2222-4222-8222-222222222222'")
        );
        assert_eq!(value["mcp"]["targets"][0]["name"].as_str(), Some("sample"));
        assert_eq!(
            value["mcp"]["targets"][0]["mcp"]["host"].as_str(),
            Some("http://sample-mcp:8080/mcp")
        );
    }

    #[test]
    fn shared_gateways_reject_stdio_and_embedded_secrets() {
        let stdio = ServerSpec {
            name: "local".to_string(),
            transport: Transport::Stdio,
            url_or_cmd: "uvx".to_string(),
            command_args: vec!["mcp-server-time".to_string()],
            auth_kind: "none".to_string(),
            credential: None,
        };
        let err = render_yaml(&spec(Mode::Shared, vec![stdio.clone()])).unwrap_err();
        assert!(err.to_string().contains("stdio"));
        assert!(!err.to_string().contains("uvx"));
        let dedicated = render_yaml(&spec(Mode::Dedicated, vec![stdio])).unwrap();
        let value: serde_json::Value = serde_saphyr::from_str(&dedicated).unwrap();
        assert_eq!(
            value["mcp"]["targets"][0]["stdio"]["cmd"].as_str(),
            Some("uvx")
        );

        let leaked = ServerSpec {
            name: "sample".to_string(),
            transport: Transport::Http,
            url_or_cmd: "https://user:super-secret@example.com/mcp".to_string(),
            command_args: vec![],
            auth_kind: "none".to_string(),
            credential: None,
        };
        let err = render_yaml(&spec(Mode::Shared, vec![leaked])).unwrap_err();
        assert!(!err.to_string().contains("super-secret"));
        assert!(!err.to_string().contains("user"));

        let keyed = ServerSpec {
            auth_kind: "key".to_string(),
            ..http_server()
        };
        let err = render_yaml(&spec(Mode::Shared, vec![keyed])).unwrap_err();
        assert!(err.to_string().contains("credentials"));
    }

    #[test]
    fn embed_writes_backend_auth_and_omit_does_not() {
        let secret = "upstream-token-sample";
        let keyed = ServerSpec {
            auth_kind: "key".to_string(),
            credential: Some(secret.to_string()),
            ..http_server()
        };
        let mut embedded = spec(Mode::Dedicated, vec![keyed.clone()]);
        embedded.credential_mode = CredentialMode::Embed;
        embedded.jwks_url = Some("https://fizzlayer.com/api/gateway/jwks".to_string());
        let yaml = render_yaml(&embedded).unwrap();
        let value: serde_json::Value = serde_saphyr::from_str(&yaml).unwrap();
        assert_eq!(
            value["mcp"]["policies"]["jwtAuth"]["jwks"]["url"].as_str(),
            Some("https://fizzlayer.com/api/gateway/jwks")
        );
        assert!(value["mcp"]["policies"]["jwtAuth"]["jwks"]["file"].is_null());
        assert_eq!(
            value["mcp"]["targets"][0]["policies"]["backendAuth"]["key"]["value"].as_str(),
            Some(secret)
        );

        let mut omitted = spec(Mode::Dedicated, vec![keyed]);
        omitted.credential_mode = CredentialMode::Omit;
        let yaml = render_yaml(&omitted).unwrap();
        assert!(!yaml.contains(secret));
        let value: serde_json::Value = serde_saphyr::from_str(&yaml).unwrap();
        assert!(value["mcp"]["targets"][0]["policies"].is_null());
        assert_eq!(value["mcp"]["targets"][0]["name"].as_str(), Some("sample"));
    }

    #[test]
    fn atomic_replace_skips_identical_bytes() {
        let dir = std::env::temp_dir().join(format!("fizz-cfg-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.yaml");
        assert!(write_if_changed(&path, "a: 1\n").unwrap());
        assert!(!write_if_changed(&path, "a: 1\n").unwrap());
        assert!(write_if_changed(&path, "a: 2\n").unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), "a: 2\n");
        assert!(!dir.join(".config.yaml.tmp").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn fleet_routes_are_isolated_and_stdio_is_rejected() {
        let secret = "upstream-token-sample";
        let mut keyed = http_server();
        keyed.auth_kind = "key".to_string();
        keyed.credential = Some(secret.to_string());
        let url_a = "https://gw.fizzlayer.com/w/22222222-2222-4222-8222-222222222222/mcp";
        let url_b = "https://gw.fizzlayer.com/w/33333333-3333-4333-8333-333333333333/mcp";
        let mut first = fleet_spec(
            "22222222-2222-4222-8222-222222222222",
            url_a,
            vec![keyed],
            30,
        );
        first.credential_mode = CredentialMode::Embed;
        let mut second_server = http_server();
        second_server.name = "other".to_string();
        second_server.url_or_cmd = "https://example.com/mcp".to_string();
        let second = fleet_spec(
            "33333333-3333-4333-8333-333333333333",
            url_b,
            vec![second_server],
            120,
        );
        let render = render_fleet_yaml(&[first.clone(), second], 3000).unwrap();
        assert!(render.skipped.is_empty());
        let yaml = render.yaml;
        assert!(!yaml.contains("stdio"));
        assert!(yaml.contains(secret));
        let value: serde_json::Value = serde_saphyr::from_str(&yaml).unwrap();
        let routes = value["binds"][0]["listeners"][0]["routes"]
            .as_array()
            .unwrap();
        for route in &routes[1..] {
            assert_eq!(
                route["backends"][0]["mcp"]["prefixMode"].as_str(),
                Some("conditional")
            );
        }
        assert_eq!(routes[0]["matches"][0]["path"]["exact"], "/health");
        assert_eq!(
            routes[1]["matches"][0]["path"]["exact"],
            "/w/22222222-2222-4222-8222-222222222222/mcp"
        );
        assert_eq!(routes[1]["policies"]["jwtAuth"]["audiences"][0], url_a);
        assert_eq!(routes[1]["policies"]["localRateLimit"][0]["maxTokens"], 30);
        assert_eq!(
            routes[1]["policies"]["mcpGuardrails"]["processors"][0]["metadata"]["aud"],
            "jwt.aud"
        );
        assert_eq!(
            routes[1]["backends"][0]["mcp"]["targets"][0]["policies"]["backendAuth"]["key"]["value"],
            secret
        );
        assert!(
            routes[2]["backends"][0]["mcp"]["targets"][0]["policies"]
                .as_object()
                .is_none()
                || routes[2]["backends"][0]["mcp"]["targets"][0]["policies"].is_null()
        );
        assert!(!routes[2].to_string().contains(secret));
        assert_eq!(routes[2]["policies"]["jwtAuth"]["audiences"][0], url_b);
        assert!(routes[0]["policies"]["authorization"].is_null());
        for (route, gateway) in routes[1..].iter().zip([
            "22222222-2222-4222-8222-222222222222",
            "33333333-3333-4333-8333-333333333333",
        ]) {
            let rule = route["policies"]["authorization"]["rules"][0]["require"]
                .as_str()
                .unwrap();
            assert!(rule.contains(&format!("jwt.gw == '{gateway}'")), "{rule}");
            assert!(rule.starts_with("jwt.ws == '11111111-1111-4111-8111-111111111111'"));
        }

        let mut omitted = first.clone();
        omitted.credential_mode = CredentialMode::Omit;
        let redacted = render_fleet_yaml(&[omitted], 3000).unwrap().yaml;
        assert!(!redacted.contains(secret));

        let stdio = ServerSpec {
            name: "local".to_string(),
            transport: Transport::Stdio,
            url_or_cmd: "uvx".to_string(),
            command_args: vec![],
            auth_kind: "none".to_string(),
            credential: None,
        };
        let bad = fleet_spec(
            "22222222-2222-4222-8222-222222222222",
            url_a,
            vec![stdio],
            30,
        );
        let render = render_fleet_yaml(&[bad], 3000).unwrap();
        assert_eq!(render.skipped.len(), 1);
        assert!(render.skipped[0].reason.contains("stdio"));
        assert!(!render.skipped[0].reason.contains("uvx"));
        assert!(!render.yaml.contains("uvx"));
        assert!(render.yaml.contains("fleet_gateways: 0"));
    }

    #[test]
    fn fleet_skips_a_bad_gateway_and_keeps_the_rest() {
        let id_a = "22222222-2222-4222-8222-222222222222";
        let id_b = "33333333-3333-4333-8333-333333333333";
        let id_c = "44444444-4444-4444-8444-444444444444";
        let url_a = format!("https://gw.fizzlayer.com/w/{id_a}/mcp");
        let url_b = format!("https://gw.fizzlayer.com/w/{id_b}/mcp");
        let owner = fleet_spec(id_a, &url_a, vec![http_server()], 30);
        let claimant = fleet_spec(id_c, &url_a, vec![http_server()], 30);
        let healthy = fleet_spec(id_b, &url_b, vec![http_server()], 30);
        let mut dedicated = fleet_spec(id_c, "https://c.example/mcp", vec![http_server()], 30);
        dedicated.mode = Mode::Dedicated;
        let render =
            render_fleet_yaml(&[claimant, healthy.clone(), owner, dedicated], 3000).unwrap();
        let value: serde_json::Value = serde_saphyr::from_str(&render.yaml).unwrap();
        let routes = value["binds"][0]["listeners"][0]["routes"]
            .as_array()
            .unwrap();
        assert_eq!(routes.len(), 3);
        assert_eq!(routes[1]["policies"]["jwtAuth"]["audiences"][0], url_a);
        assert!(routes[1].to_string().contains(id_a));
        assert!(!routes[1].to_string().contains(id_c));
        assert_eq!(routes[2]["policies"]["jwtAuth"]["audiences"][0], url_b);
        let skipped: Vec<_> = render.skipped.iter().map(|s| s.gateway_id).collect();
        assert_eq!(skipped, vec![Uuid::parse_str(id_c).unwrap(); 2]);
        assert!(
            render
                .skipped
                .iter()
                .any(|s| s.reason.contains("duplicate"))
        );
        assert!(render.skipped.iter().any(|s| s.reason.contains("shared")));

        // No claimant owns a non-canonical path, so none of them gets it.
        let one = fleet_spec(
            id_a,
            "https://x.example/custom/mcp",
            vec![http_server()],
            30,
        );
        let two = fleet_spec(
            id_c,
            "https://y.example/custom/mcp",
            vec![http_server()],
            30,
        );
        let render = render_fleet_yaml(&[one, two, healthy], 3000).unwrap();
        assert_eq!(render.skipped.len(), 2);
        assert!(!render.yaml.contains("/custom/mcp"));
        assert!(render.yaml.contains(&url_b));
    }

    #[test]
    fn upstream_binary_accepts_the_render_when_requested() {
        let Some(bin) = upstream_binary() else {
            assert!(
                std::env::var("REQUIRE_UPSTREAM_VALIDATE").ok().as_deref() != Some("1"),
                "AGENTGATEWAY_BIN must point at the pinned agentgateway binary"
            );
            return;
        };
        let dir = std::env::temp_dir().join(format!("fizz-ag-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let jwks = dir.join("jwks.json");
        fs::write(&jwks, br#"{"keys":[]}"#).unwrap();
        let mut rendered = spec(Mode::Shared, vec![http_server()]);
        rendered.jwks_file = jwks.display().to_string();
        let yaml = render_yaml(&rendered).unwrap();
        let config = dir.join("config.yaml");
        fs::write(&config, yaml).unwrap();
        let output = std::process::Command::new(&bin)
            .arg("--validate-only")
            .arg("-f")
            .arg(&config)
            .output()
            .expect("run agentgateway");
        assert!(
            output.status.success(),
            "validate failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let fleet = render_fleet_yaml(
            &[fleet_spec(
                "22222222-2222-4222-8222-222222222222",
                "https://gw.fizzlayer.com/w/22222222-2222-4222-8222-222222222222/mcp",
                vec![http_server()],
                30,
            )],
            3000,
        )
        .unwrap()
        .yaml;
        let fleet_path = dir.join("fleet.yaml");
        fs::write(&fleet_path, fleet).unwrap();
        let fleet_out = std::process::Command::new(&bin)
            .arg("--validate-only")
            .arg("-f")
            .arg(&fleet_path)
            .output()
            .expect("run agentgateway");
        assert!(
            fleet_out.status.success(),
            "fleet validate failed: {}",
            String::from_utf8_lossy(&fleet_out.stderr)
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hosted_image_pins_the_same_digest() {
        let hosted = fs::read_to_string(manifest_path("docker/Dockerfile.hosted")).unwrap();
        assert!(hosted.contains(pin::digest()));
        assert!(!hosted.contains(":latest"));
    }

    fn manifest_path(relative: &str) -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(relative)
    }

    /// Cargo runs this test with the crate directory as the working directory,
    /// while CI sets a path relative to the repository root.
    fn upstream_binary() -> Option<std::path::PathBuf> {
        let raw = std::env::var("AGENTGATEWAY_BIN").ok()?;
        if raw.is_empty() {
            return None;
        }
        let given = std::path::PathBuf::from(&raw);
        if given.is_file() {
            return Some(given);
        }
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let from_crate = manifest.join(&given);
        if from_crate.is_file() {
            return Some(from_crate);
        }
        let stripped = given.strip_prefix("gateway").ok()?;
        let from_root_prefix = manifest.join(stripped);
        from_root_prefix.is_file().then_some(from_root_prefix)
    }
}
