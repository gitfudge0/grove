FROM node:24-alpine
WORKDIR /srv/relay
COPY server.mjs .
USER node
EXPOSE 8443
HEALTHCHECK --interval=30s --timeout=5s CMD ["node", "-e", "fetch('http://127.0.0.1:'+(process.env.GROVE_RELAY_HEALTH_PORT||9090)+'/healthz').then(r=>process.exit(r.ok?0:1))"]
CMD ["node", "server.mjs"]
