-- Make each gateway's public URL unique. Client tokens carry the public URL
-- as their audience, so it should name exactly one gateway. This migration:
--
-- 1. Rewrites every shared gateway to its canonical URL,
--    https://gw.fizzlayer.com/w/<id>/mcp, which is what the shared fleet
--    serves. Tokens minted for a rewritten gateway no longer match its
--    audience and must be minted again.
-- 2. Where two or more gateways still share a public_url, keeps the shared
--    gateway if there is one (its URL names its own id), otherwise the oldest.
--    Each other gateway in the group gets the unroutable URL
--    https://duplicate.invalid/<id>/mcp, and its client tokens are revoked.
--    Its owner can delete it and create it again with a URL of their own.
-- 3. Adds a unique index on public_url.
-- 4. Replaces ctl_create. A shared gateway rejects a caller-supplied URL.
--    Other modes cannot claim a URL under gw.fizzlayer.com, except a dedicated
--    gateway naming its own hostname. A URL already in use returns url_taken.

update gateway.gateways
set public_url = 'https://gw.fizzlayer.com/w/' || id::text || '/mcp',
    config_revision = config_revision + 1
where mode = 'shared'
  and public_url <> 'https://gw.fizzlayer.com/w/' || id::text || '/mcp';

with duplicate as (
  select id
  from (
    select id, row_number() over (
      partition by public_url
      order by (mode = 'shared') desc, created_at, id
    ) as n
    from gateway.gateways
  ) ranked
  where n > 1
),
revoked as (
  update gateway.client_tokens t
  set revoked_at = now()
  where t.revoked_at is null
    and t.gateway_id in (select id from duplicate)
)
update gateway.gateways g
set public_url = 'https://duplicate.invalid/' || g.id::text || '/mcp',
    config_revision = g.config_revision + 1
where g.id in (select id from duplicate);

create unique index gateways_public_url_idx on gateway.gateways (public_url);

create or replace function gateway.ctl_create(p_user uuid, p_payload jsonb)
returns jsonb
language plpgsql
security definer
set search_path = ''
as $$
declare
  v_workspace uuid;
  v_role text;
  v_limited jsonb;
  v_name text;
  v_mode text;
  v_region text;
  v_url text;
  v_port integer;
  v_hash text;
  v_id uuid;
  v_gw_limit integer;
  v_dedicated boolean;
  v_count integer;
begin
  v_limited := gateway.rate('gateway_write', p_user::text, 60);
  if v_limited is not null then return v_limited; end if;
  v_workspace := gateway.ensure_owner(p_user);
  if v_workspace is null then return jsonb_build_object('error', 'not_found'); end if;
  select m.role into v_role from gateway.members m
  where m.workspace_id = v_workspace and m.user_id = p_user;
  if v_role is null or v_role not in ('owner', 'admin') then
    return jsonb_build_object('error', 'forbidden');
  end if;
  perform pg_advisory_xact_lock(hashtextextended('fizz_gateway:' || v_workspace::text, 0));
  perform gateway.apply_caps(v_workspace);
  v_name := p_payload->>'name';
  v_mode := nullif(p_payload->>'mode', '');
  v_region := nullif(p_payload->>'region', '');
  v_url := nullif(p_payload->>'public_url', '');
  v_port := coalesce((p_payload->>'listen_port')::integer, 3000);
  v_hash := p_payload->>'registration_hash';
  select pl.gateway_limit, pl.gateway_dedicated into v_gw_limit, v_dedicated
  from gateway.limits(v_workspace) pl;
  if v_mode is null then
    v_mode := case when coalesce(v_dedicated, false) then 'dedicated' else 'shared' end;
  end if;
  if v_name is null or v_name !~ '^[a-z][a-z0-9-]{0,40}$' or right(v_name, 1) = '-'
    or v_mode not in ('shared', 'dedicated', 'selfhost')
    or v_port is null or v_port < 1 or v_port > 65535
    or v_hash is null or v_hash !~ '^[0-9a-f]{64}$'
    or (v_region is not null and (char_length(v_region) > 40 or v_region !~ '^[A-Za-z0-9_-]+$'))
    or (v_url is not null and (
      char_length(v_url) < 8 or char_length(v_url) > 300
      or v_url !~ '^https?://[^[:space:]@]+$' or v_url ~ '[[:cntrl:]]'
    )) then
    return jsonb_build_object('error', 'invalid_request');
  end if;
  if v_mode = 'dedicated' and not coalesce(v_dedicated, false) then
    return jsonb_build_object('error', 'dedicated_not_included');
  end if;
  if nullif(p_payload->>'id', '') is null then
    v_id := gen_random_uuid();
  else
    v_id := (p_payload->>'id')::uuid;
  end if;
  -- A shared gateway is always served at its own path on the shared fleet.
  -- Other modes may name their own URL, but not one under gw.fizzlayer.com
  -- that the platform would hand to another gateway.
  if v_mode = 'shared' then
    if v_url is not null then
      return jsonb_build_object('error', 'invalid_request');
    end if;
    v_url := 'https://gw.fizzlayer.com/w/' || v_id::text || '/mcp';
  elsif v_url is null then
    if v_mode = 'selfhost' then
      return jsonb_build_object('error', 'invalid_request');
    end if;
    v_url := 'https://' || v_name || '.gw.fizzlayer.com/mcp';
  elsif v_url ~* '^https?://([^/:]*\.)?gw\.fizzlayer\.com(:[0-9]*)?(/|$)'
    and not (v_mode = 'dedicated' and v_url = 'https://' || v_name || '.gw.fizzlayer.com/mcp') then
    return jsonb_build_object('error', 'invalid_request');
  end if;
  if exists (select 1 from gateway.gateways g where g.public_url = v_url) then
    return jsonb_build_object('error', 'url_taken');
  end if;
  select count(*) into v_count from gateway.gateways where workspace_id = v_workspace;
  if v_gw_limit is not null and v_count >= v_gw_limit then
    return jsonb_build_object('error', 'gateway_limit');
  end if;
  insert into gateway.gateways (id, workspace_id, name, mode, region, public_url, listen_port)
  values (v_id, v_workspace, v_name, v_mode, v_region, v_url, v_port);
  insert into gateway.registration_tokens (gateway_id, token_hash)
  values (v_id, decode(v_hash, 'hex'));
  return jsonb_build_object('gateway', gateway.gateway_json(v_id) || jsonb_build_object('role', v_role));
end;
$$;
