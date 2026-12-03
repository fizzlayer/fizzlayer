# Supabase Compute builds this directory. The proxy and the sidecars are the
# image CI publishes to Docker Hub as fizzlayer/fizzlayer-hosted-gateway.
# Replace :latest with the sha- tag of the commit you deploy.
# Compute reads the start command from this final stage. The base image's
# ENTRYPOINT is not visible to that check.
FROM fizzlayer/fizzlayer-hosted-gateway:sha-8cf462d3a3b1b8e50c377ea8d33fc6d83dc92275
EXPOSE 3000
ENTRYPOINT ["/usr/local/bin/hosted-entrypoint"]
