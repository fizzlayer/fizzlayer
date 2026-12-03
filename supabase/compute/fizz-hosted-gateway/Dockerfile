# Supabase Compute builds this directory. The proxy and the sidecars are the
# image CI publishes to Docker Hub as fizzlayer/fizzlayer-hosted-gateway.
# Replace :latest with the sha- tag of the commit you deploy.
# Compute reads the start command from this final stage. The base image's
# ENTRYPOINT is not visible to that check.
FROM fizzlayer/fizzlayer-hosted-gateway:sha-f01768b63e5a2e8a47116189e6ca0ac38fb5d429
EXPOSE 3000
ENTRYPOINT ["/usr/local/bin/hosted-entrypoint"]
