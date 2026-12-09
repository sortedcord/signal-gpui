# Experimental signal-cli image backend

This developer-only overlay restores the image handoff for sgi. It targets the JVM build of signal-cli `v0.14.10`, commit `8890c1bb7fd266444e83f6c5a91a7d5b6095d2b3`, with bundled `signal-service-java 2.15.3_unofficial_157`. The patch contains modifications to signal-cli as of 2026-12-09 and is distributed under [signal-cli's GPLv3 license](LICENSE). No upstream binaries are included.

## Rebuild and verify offline

Use a trusted stock JVM distribution, Java 25, ECJ 3.44.0, and Linux with `bwrap` and Python 3. Get the exact [signal-cli source tag](https://github.com/AsamK/signal-cli/tree/v0.14.10) and the [ECJ compiler](https://repo.maven.apache.org/maven2/org/eclipse/jdt/ecj/3.44.0/). From the sgi checkout:

```bash
bash tools/signal-cli-images/verify.sh \
  /path/to/signal-cli-source /path/to/signal-cli-0.14.10 \
  /path/to/java-25 /path/to/ecj-3.44.0.jar "$PWD/target/sgi-image-backend"
```

The output directory must not already exist. The script archives the pinned source, checks and applies the patch, and compiles only the changed production sources against the release JARs. It runs the Java cache/wire probe and accountless RPC launches with and without the new flag in a network-disabled sandbox with no account files. The resulting launcher is **not** sandboxed. Building at the path shown above enables previews in **My session** unless `SIGNAL_CLI` is explicitly overridden. To build for offline testing without changing normal launcher behavior, use a different output directory. The native UI fixture uses synthetic events and PNG cache files without linking a phone.

## Contract and limits

- sgi's stock mode still uses `--ignore-attachments`. Its developer mode additionally passes `jsonRpc --receive-images-only`; this is default-off and forces the bulk attachment branch off even when used without `--ignore-attachments`. The existing stock long-text path is unchanged.
- The opt-in path considers a single top-level JPEG/PNG in an ordinary receive or a sent transcript from the same account. View-once, expiring, edit and story media do not enter this image path. Quotes, previews and other nested media do not receive a handle.
- One transfer per process, at most 9 MiB of ciphertext. The pinned [CDN download loop](https://github.com/Turasa/libsignal-service-java/blob/6d6f87d5722a369caac59444b692ce9e8f0fdb8d/lib/libsignal-service/src/main/java/org/whispersystems/signalservice/internal/push/PushServiceSocket.java#L585-L638) checks both the advertised response length and bytes read. The cache validates the plaintext length against the pointer (at most 8 MiB), image type and header dimensions (8,192 px per edge and 12 million pixels). Full bounded decoding still happens in sgi.
- The JSON retains the standard attachment `id` and adds `sgiCacheHandle` only after a private cache file is ready. Each publication gets a fresh `v1-` handle so cleanup of a previous publication cannot delete a concurrently downloaded replacement. Files are `0600` under `data/received-images-<ACI>/` (`0700`), relative to the backend data directory. Cache files are plaintext. At most 64 MiB / 512 ready images are stored per account, plus one staging file of up to 9 MiB. Validated new images evict the oldest writes as needed. The next cache access removes a recognized private staging file left by an interrupted write. sgi queues unreferenced `v1-` handles for removal on message deletion; legacy handles are left to eviction.
- The probe verifies storage and JSON mapping with generated fixtures. The RPC launch test verifies startup and subscription, not real CDN downloads, account-bearing dispatch, native rendering, or an upstream Gradle build. This is not a supported live-media backend.
