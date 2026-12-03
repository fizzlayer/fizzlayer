-- Shared (hosted) gateways only proxy to public https servers.
--
-- The shared fleet is one process for every tenant inside Fizzlayer's
-- network. Its upstreams must be public https URLs: a literal address must be
-- public, and a name must have at least two labels, a last label that starts
-- with a letter, and no special-use suffix. The API also resolves the name at
-- save time and sends resolves_public, which this function requires for a
-- shared gateway, because SQL cannot resolve names.
--
-- Dedicated and self-hosted gateways run on their owner's network and keep
-- reaching private addresses.
--
-- Existing shared-gateway servers that fail the check are disabled, not
-- deleted, and gateway.enabled_servers leaves them out of shared configs even
-- if a later plan change turns them back on.

create function gateway.upstream_url_ok(p_url text)
returns boolean
language plpgsql
immutable
set search_path = ''
as $$
declare
  v_host text;
  v_ip inet;
begin
  if p_url is null or char_length(p_url) > 500 or not public.fizz_webhook_url_ok(p_url) then
    return false;
  end if;
  v_host := lower(substring(p_url from '^https://([^/?#]*)'));
  if left(v_host, 1) = '[' then
    v_host := split_part(substr(v_host, 2), ']', 1);
  else
    v_host := split_part(v_host, ':', 1);
  end if;
  begin
    v_ip := v_host::inet;
  exception when others then
    v_ip := null;
  end;
  if v_ip is not null then
    -- fizz_webhook_url_ok already refused the private and reserved ranges.
    -- These also carry or translate to IPv4 that the fleet could reach.
    return not (
      v_ip <<= '192.88.99.0/24' or v_ip <<= '::/96' or v_ip <<= '100::/64'
      or v_ip <<= '2001::/32' or v_ip <<= '2001:2::/48' or v_ip <<= '2002::/16'
      or v_ip <<= '64:ff9b::/96' or v_ip <<= '64:ff9b:1::/48' or v_ip <<= 'fec0::/10'
    );
  end if;
  -- Numeric forms such as 127.1 are addresses to a resolver, not names.
  return v_host ~ '\.[a-z][a-z0-9-]*$';
end;
$$;

create or replace function gateway.enabled_servers(p_gateway uuid, p_with_secret boolean)
returns jsonb
language sql
stable
security definer
set search_path = ''
as $$
  select coalesce(jsonb_agg(jsonb_build_object(
    'name', s.name,
    'transport', s.transport,
    'url', s.url_or_cmd,
    'args', to_jsonb(s.command_args),
    'auth_kind', s.auth_kind,
    'ciphertext', case when p_with_secret then encode(sec.ciphertext, 'base64') else null end,
    'key_id', case when p_with_secret then sec.key_id else null end
  ) order by s.name), '[]'::jsonb)
  from gateway.servers s
  join gateway.gateways g on g.id = s.gateway_id
  left join lateral (
    select c.ciphertext, c.key_id
    from gateway.secrets c
    where c.server_id = s.id
    order by c.created_at desc
    limit 1
  ) sec on true
  where s.gateway_id = p_gateway
    and s.enabled
    and (g.mode <> 'shared' or s.transport = 'stdio' or gateway.upstream_url_ok(s.url_or_cmd));
$$;

create or replace function gateway.ctl_add_server(p_user uuid, p_payload jsonb)
returns jsonb
language plpgsql
security definer
set search_path = ''
as $$
declare
  v_access jsonb;
  v_id uuid;
  v_workspace uuid;
  v_mode text;
  v_name text;
  v_transport text;
  v_url text;
  v_args text[];
  v_auth text;
  v_cipher text;
  v_key text;
  v_stdio boolean;
  v_limit integer;
  v_count integer;
  v_server uuid;
begin
  v_access := gateway.rate('gateway_write', p_user::text, 60);
  if v_access is not null then return v_access; end if;
  v_id := (p_payload->>'gateway_id')::uuid;
  v_access := gateway.access(p_user, v_id, true);
  if v_access ? 'error' then return v_access; end if;
  v_workspace := (v_access->>'workspace_id')::uuid;
  select g.mode into v_mode from gateway.gateways g where g.id = v_id;
  v_name := p_payload->>'name';
  v_transport := coalesce(p_payload->>'transport', 'http');
  v_url := p_payload->>'url';
  v_auth := coalesce(p_payload->>'auth_kind', 'none');
  v_cipher := nullif(p_payload->>'ciphertext', '');
  v_key := nullif(p_payload->>'key_id', '');
  select coalesce(array_agg(elem), '{}') into v_args
  from jsonb_array_elements_text(coalesce(p_payload->'args', '[]'::jsonb)) elem;
  if v_name is null or v_name !~ '^[a-z][a-z0-9_-]{0,40}$'
    or v_transport not in ('http', 'sse', 'stdio')
    or v_auth not in ('none', 'key', 'passthrough')
    or v_url is null or char_length(v_url) < 1 or char_length(v_url) > 500 or v_url ~ '[[:cntrl:]]'
    or cardinality(v_args) > 32
    or exists (
      select 1 from unnest(v_args) arg
      where char_length(arg) > 200 or arg ~ '[[:cntrl:]]'
    ) then
    return jsonb_build_object('error', 'invalid_request');
  end if;
  if v_transport in ('http', 'sse')
    and (v_url !~ '^https?://[^[:space:]@]+$' or char_length(v_url) < 8) then
    return jsonb_build_object('error', 'invalid_request');
  end if;
  if v_transport = 'stdio' and v_url ~ '[[:space:]]' then
    return jsonb_build_object('error', 'invalid_request');
  end if;
  if v_auth = 'key' and (v_cipher is null or v_key is null or v_key <> 'v1') then
    return jsonb_build_object('error', 'invalid_request');
  end if;
  if v_auth <> 'key' and v_cipher is not null then
    return jsonb_build_object('error', 'invalid_request');
  end if;
  select pl.gateway_stdio, pl.mcp_server_limit into v_stdio, v_limit
  from gateway.limits(v_workspace) pl;
  if v_transport = 'stdio' and not coalesce(v_stdio, false) then
    return jsonb_build_object('error', 'stdio_not_included');
  end if;
  if v_transport = 'stdio' and v_mode = 'shared' then
    return jsonb_build_object('error', 'stdio_shared');
  end if;
  if v_mode = 'shared' and v_transport in ('http', 'sse')
    and (not gateway.upstream_url_ok(v_url)
      or (p_payload->'resolves_public') is distinct from 'true'::jsonb) then
    return jsonb_build_object('error', 'upstream_not_public');
  end if;
  select count(*) into v_count from gateway.servers where gateway_id = v_id;
  if v_limit is not null and v_count >= v_limit then
    return jsonb_build_object('error', 'server_limit');
  end if;
  v_server := gen_random_uuid();
  insert into gateway.servers (id, gateway_id, name, transport, url_or_cmd, command_args, auth_kind)
  values (v_server, v_id, v_name, v_transport, v_url, v_args, v_auth);
  if v_auth = 'key' then
    insert into gateway.secrets (server_id, ciphertext, key_id)
    values (v_server, decode(v_cipher, 'base64'), v_key);
  end if;
  -- A new server starts open: every tool on it is allowed until a narrower
  -- rule says otherwise. The owner can change this default rule like any other.
  insert into gateway.policies (gateway_id, server_id, tool_name, effect, notify_channel)
  values (v_id, v_server, '*', 'allow', 'log');
  perform gateway.touch(v_id);
  return jsonb_build_object('server', gateway.server_json(v_server));
end;
$$;

with refused as (
  update gateway.servers s
  set enabled = false
  from gateway.gateways g
  where g.id = s.gateway_id
    and g.mode = 'shared'
    and s.enabled
    and s.transport in ('http', 'sse')
    and not gateway.upstream_url_ok(s.url_or_cmd)
  returning s.gateway_id
)
update gateway.gateways g
set config_revision = g.config_revision + 1
where g.id in (select distinct refused.gateway_id from refused);

revoke all on function
  gateway.upstream_url_ok(text),
  gateway.enabled_servers(uuid, boolean),
  gateway.ctl_add_server(uuid, jsonb)
from public, anon, authenticated;
