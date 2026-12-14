# Built by .github/workflows/deploy.yml, from a folder that holds exactly these files.
FROM scratch

COPY ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
# Leptos looks for it beside the executable.
COPY hash.txt /hash.txt
COPY site /site
COPY server /server

ENV LEPTOS_OUTPUT_NAME=sapotea \
    LEPTOS_SITE_ROOT=/site \
    LEPTOS_HASH_FILES=true \
    LEPTOS_SITE_ADDR=0.0.0.0:3000
EXPOSE 3000
# Nobody: it has no need of root.
USER 65534:65534
ENTRYPOINT ["/server"]
