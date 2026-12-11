# Images

## Upload

`POST /api/images`, multipart, authenticated.

- Accept JPEG, PNG, and WebP, detected from the bytes rather than the declared type. Reject GIF. Cap the size at 10 MB.
- Run decode, crop, resize, and encode in `spawn_blocking`.
- Use pure-Rust encoders that work on musl: `zenwebp` (WebP, quality 80) and `ravif` (AVIF, quality 70, without its `asm` feature).
- Generate widths 128, 256, 512, and 1024, plus the original width. Never upscale.
- Encode one small variant during the request, then let a scheduled task produce the rest with a retry cap. `variant_widths` lists only what is stored, so a `srcset` never points at a missing file.
- Compute a blurhash and store a WebP placeholder data URI.
- Deduplicate per owner on a SHA-256 of the bytes and the processing parameters.
- Store variants at `images/{uuid}/{width}.{webp|avif}` and the untouched original at `originals/{uuid}.{ext}`.

## Storage

`Storage` is an enum, not `dyn Trait`: `Local` writes to disk when `ENV=local` and in tests, and `Gcs` uses a private bucket. GCS authenticates through the Cloud Run metadata server. There are no key files.

## Serving

`GET /api/images/{uuid}/{filename}` proxies the bucket. Return 404 unless the filename is `<width>.<avif|webp>`. Send an `ETag` and an immutable one-year cache header. A new image gets a new UUID.

## Display

Embed the shared `ImageDisplay` struct in responses. Build the `srcset` from `variant_widths` with the shared URL helper, and show the placeholder until the image loads.
