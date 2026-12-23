# Images

Formats, crates, the upload component, processing, and the scheduled conversion are in [Architecture](architecture.md#image-pipeline).

## Upload

`POST /api/images`, multipart, authenticated. Store variants at `images/{uuid}/{width}.{webp|avif}` and the untouched original at `originals/{uuid}.{ext}`.

## Storage

`Storage` is an enum, not `dyn Trait`: `Local` writes to disk when `ENV=local` and in tests, and `Gcs` uses a private bucket. GCS authenticates through the Cloud Run metadata server. There are no key files.

## Serving

`GET /api/images/{uuid}/{filename}` proxies the bucket. Return 404 unless the filename is `<width>.<avif|webp>`. Send an `ETag` and an immutable one-year cache header. A new image gets a new UUID.

## Display

Embed the shared `ImageDisplay` struct in responses. Build the `srcset` from `variant_widths` with the shared URL helper, and show the placeholder until the image loads. Set the `<img>` `width` and `height` attributes from `ImageDisplay` so the browser reserves the space and the page does not shift while the image loads.
