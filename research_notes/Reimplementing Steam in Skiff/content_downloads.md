# Steam content system: how a third-party client downloads, installs, updates and verifies Steam games

Scope: the SteamPipe content pipeline as seen from a non-Valve client (depots, manifests, keys, CDN, chunks, delta updates, verify, install layout), plus reference implementations. Login, CM connection and PICS transport are covered elsewhere. Researched 2026-11-29, mainly from source code: DepotDownloader `master` (pushed 2026-11-29), SteamKit2 `master` (pushed 2026-11-11), node-steam-user `master`, and SteamDatabase/Protobufs.

Source shorthand used below:
- DD-CD = [DepotDownloader ContentDownloader.cs](https://github.com/SteamRE/DepotDownloader/blob/master/DepotDownloader/ContentDownloader.cs)
- DD-S3 = [DepotDownloader Steam3Session.cs](https://github.com/SteamRE/DepotDownloader/blob/master/DepotDownloader/Steam3Session.cs)
- DD-README = [DepotDownloader README](https://github.com/SteamRE/DepotDownloader/blob/master/README.md)
- SK-Client = [SteamKit2 CDN/Client.cs](https://github.com/SteamRE/SteamKit/blob/master/SteamKit2/SteamKit2/Steam/CDN/Client.cs)
- SK-Chunk = [SteamKit2 CDN/DepotChunk.cs](https://github.com/SteamRE/SteamKit/blob/master/SteamKit2/SteamKit2/Steam/CDN/DepotChunk.cs)
- SK-Lancache = [SteamKit2 CDN/ClientLancache.cs](https://github.com/SteamRE/SteamKit/blob/master/SteamKit2/SteamKit2/Steam/CDN/ClientLancache.cs)
- SK-Manifest = [SteamKit2 Types/DepotManifest.cs](https://github.com/SteamRE/SteamKit/blob/master/SteamKit2/SteamKit2/Types/DepotManifest.cs)
- SK-CSDS = [SteamKit2 WebAPI/ContentServerDirectoryService.cs](https://github.com/SteamRE/SteamKit/blob/master/SteamKit2/SteamKit2/Steam/WebAPI/ContentServerDirectoryService.cs)
- SK-VZip = [SteamKit2 Util/VZipUtil.cs](https://github.com/SteamRE/SteamKit/blob/master/SteamKit2/SteamKit2/Util/VZipUtil.cs), SK-VZstd = [Util/VZstdUtil.cs](https://github.com/SteamRE/SteamKit/blob/master/SteamKit2/SteamKit2/Util/VZstdUtil.cs)
- SK-Lang = [SteamKit2 SteamLanguage.cs (generated enums)](https://github.com/SteamRE/SteamKit/blob/master/SteamKit2/SteamKit2/Base/Generated/SteamLanguage.cs)
- PB-Manifest = [SteamDatabase/Protobufs content_manifest.proto](https://github.com/SteamDatabase/Protobufs/blob/master/steam/content_manifest.proto)
- PB-CS = [SteamDatabase/Protobufs steammessages_contentsystem.steamclient.proto](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_contentsystem.steamclient.proto)
- NSU-cdn = [node-steam-user components/cdn.js](https://github.com/DoctorMcKay/node-steam-user/blob/master/components/cdn.js)
- SW-Upload = [Steamworks "Uploading to Steam" (SteamPipe) docs](https://partner.steamgames.com/doc/sdk/uploading)

## Depots: how depots map to apps, and choosing depots for Proton vs native Linux

### Takeaway
An app's PICS appinfo has a `depots` section keyed by depot id; each depot has an optional `config` block (`oslist`, `osarch`, `language`, `lowviolence`), a `manifests` block keyed by branch name with a `gid` (the manifest id), or a `depotfromapp` redirect; `depots/branches/<name>/buildid` gives the build. Depot selection is a plain filter on `config`. For Proton you filter with os = `windows`, for native with os = `linux`, then check the user's packages actually include the depot.

### Cited Findings
- DepotDownloader reads four appinfo sections by name: `common`, `extended`, `config`, `depots` — DD-CD (`GetSteam3AppSection`).
- Build number per branch is `depots` → `branches` → `<branch>` → `buildid`; the default branch name is the constant `"public"` — DD-CD (`GetSteam3AppBuildNumber`, `DEFAULT_BRANCH = "public"`).
- Manifest id per depot and branch: `depots/<depotid>/manifests/<branch>/gid`. If the branch is not public and no `gid` is there, "Either the branch just doesn't exist, or it has a password"; DD then submits the password with `CheckAppBetaPassword(appid, password)`, which returns per-branch keys (`AppBetaPasswords`), and fetches the hidden branch's depot section with `PICSGetPrivateBeta(appid, accessToken, branch, branchPassword)` — DD-CD; DD-S3.
- If the requested branch has no manifest for a depot, DD warns and falls back to `public` — DD-CD.
- `depotfromapp`: shared depots "can either provide manifests, or leave you relying on their parent app"; if `manifests` is absent and `depotfromapp` is present, DD requests appinfo for the other app and recursively reads the manifest from that app's depot section (with a guard against `depotfromapp` == self). DD notes that in the latter case `sharedinstall` "will exist (and equals 2 in the one existance I know of)" but deliberately does not rely on it; test cases 111710 and 346680 — DD-CD.
- Depot filter when downloading a whole app (no explicit depot list): skip when `config/oslist` (comma-separated) does not contain the target OS; skip when `config/osarch` ≠ target arch; skip when `config/language` ≠ target language (default `"english"`); skip when `config/lowviolence` is true unless low-violence was requested. Depots with no `config`, or empty values, are always included — DD-CD.
- DD exposes these as `-os <os>` ("windows, macos or linux, default: OS the program is currently running on"), `-osarch <arch>` ("32 or 64"), `-all-platforms`, `-all-languages`, `-lowviolence`, `-beta`, `-branchpassword` — DD-README.
- Entitlement check: DD loads PICS package info for every package in the user's licence list and accepts a depot if its id is in the package's `appids` or `depotids`; anonymous accounts use package 17906 only. A `common/FreeToDownload` flag also grants access — DD-CD (`AccountHasAccess`).
- Steamworks side: DLC "is built as a depot of the base game"; depots have a Language and OS setting ("[All languages]", "[All OSes]" by default); "depots will need to be included in a package to grant you ownership" — SW-Upload.
- node-steam-user's `getManifestRequestCode` passes `app_branch` and `branch_password_hash` = SHA-1 of the branch password — NSU-cdn.

### Inferences
- For Skiff, the depot plan per app is: (1) PICS appinfo for the app; (2) walk `depots`, drop non-numeric keys (`branches`, `baselanguages`, etc.); (3) apply the `config` filter with os = `windows` for Proton or `linux` for native; (4) intersect with the licence's `depotids`, which removes unowned DLC depots; (5) resolve `depotfromapp`; (6) read `manifests/<branch>/gid`. When a game has both Linux and Windows depots, the user's choice (native vs Proton) decides the `os` filter. Mixing the two gives a broken install, since language and shared depots are often OS-agnostic but the main depot is not.
- DLC depots appear inside the base app's `depots` section (the Steamworks doc says DLC is a depot of the base game), so "optional parts" in Skiff map naturally to "owned DLC depots plus language depots". Each DLC depot entry likely carries a `dlcappid` key (it also shows up in `InstalledDepots` in appmanifests, see below), but I did not find the appinfo key confirmed in source here.
- The `-os` default in DD is the host OS. A Linux launcher must override it to `windows` explicitly for Proton titles.

### Gaps
- No primary source found for the exact semantics of `sharedinstall` values (DD itself says it is "unknown"), or for `depotfromapp` vs `sharedinstall` in Steam client logic. Common redistributable depots (e.g. 228980-family) are shared this way, but I did not verify which keys they use.
- The `encryptedmanifests` branch form (older encrypted gid per branch) was not seen in current DD source; current DD uses `PICSGetPrivateBeta` instead. Whether `encryptedmanifests` still exists in appinfo in 2026 is unconfirmed.
- Valve's documentation does not describe `depotfromapp` at all (SW-Upload).

## Manifests and keys: manifest ids, request codes, depot keys and the manifest format

### Takeaway
To download a depot you need (a) its manifest gid from PICS, (b) a short-lived manifest request code from the unified service `ContentServerDirectory.GetManifestRequestCode#1`, and (c) the 32-byte AES depot key from `GetDepotDecryptionKey`. The manifest is a ZIP containing one file made of magic-tagged protobuf sections (payload, metadata, signature, end), with filenames AES-encrypted and Base64-encoded when `filenames_encrypted` is set.

### Cited Findings
- Request-code RPC: `CContentServerDirectory_GetManifestRequestCode_Request { app_id=1; depot_id=2; manifest_id=3; app_branch=4; branch_password_hash=5 }` → `Response { uint64 manifest_request_code = 1 }` — PB-CS.
- node-steam-user sends it as unified method `ContentServerDirectory.GetManifestRequestCode#1` with a 10 s timeout and `branch_password_hash: sha1(branchPassword)` — NSU-cdn.
- A code of 0 means none was granted; DD prints "old manifests may not be available for anonymous accounts" when unauthenticated — DD-S3.
- Request-code expiry: DD caches the code and re-requests it once 5 minutes have passed (`manifestRequestCodeExpiration = now.Add(TimeSpan.FromMinutes(5))`), inside the manifest-download retry loop — DD-CD. (This is DD's own policy, not a documented Valve TTL.)
- Depot key: DD calls `steamApps.GetDepotDecryptionKey(depotId, appid)`, requires `EResult.OK`, and caches `DepotKeys[depotId]` (a `byte[]`) — DD-S3. SteamKit asserts depot keys are 32 bytes — SK-Chunk, SK-Manifest.
- Manifest URL: `depot/{depotId}/manifest/{manifestId}/5/{manifestRequestCode}` (or without the code when it is 0); `MANIFEST_VERSION = 5` — SK-Client.
- The manifest response is a ZIP archive; SteamKit opens it with `ZipArchive` and asserts "the zip to contain only one file" — SK-Client.
- Section magics in the inner file: `PROTOBUF_PAYLOAD_MAGIC = 0x71F617D0`, `PROTOBUF_METADATA_MAGIC = 0x1F4812BE`, `PROTOBUF_SIGNATURE_MAGIC = 0x1B81B817`, `PROTOBUF_ENDOFMANIFEST_MAGIC = 0x32C415AB`; there is also a legacy binary `Steam3Manifest.MAGIC` path — SK-Manifest.
- `ContentManifestPayload.FileMapping { filename=1; size=2; flags=3; sha_filename=4; sha_content=5; repeated ChunkData chunks=6; linktarget=7 }`; `ChunkData { bytes sha=1; fixed32 crc=2; uint64 offset=3; uint32 cb_original=4; uint32 cb_compressed=5 }` — PB-Manifest.
- `ContentManifestMetadata { depot_id=1; gid_manifest=2; creation_time=3; filenames_encrypted=4; cb_disk_original=5; cb_disk_compressed=6; unique_chunks=7; crc_encrypted=8; crc_clear=9 }`; `ContentManifestSignature { bytes signature=1 }` — PB-Manifest.
- There is also `ContentDeltaChunks` (`sha_source`, `sha_target`, `size_original`, `patch_method`, `chunk`, `size_delta`, with `manifest_id_source/target`) and `EContentDeltaChunkDataLocation` (in protobuf / after protobuf) — PB-Manifest. Plus `ContentServerDirectory.GetDepotPatchInfo(appid, depotid, source_manifestid, target_manifestid)` → `is_available, patch_size, patched_chunks_size` — PB-CS.
- Filename decryption: each `filename` (and `linktarget`) is Base64; decode, AES-256 ECB-decrypt the first 16 bytes to get the IV, then AES-256-CBC (PKCS7) decrypt the rest; strip one trailing NUL; replace the alternate directory separator; UTF-8 decode. After decrypting, SteamKit sorts files case-insensitively by name "because that's what Steam does" — SK-Manifest.
- `EDepotFileFlag`: UserConfig=1, VersionedUserConfig=2, Encrypted=4, ReadOnly=8, Hidden=16, Executable=32, Directory=64, CustomExecutable=128, InstallScript=256, Symlink=512 — SK-Lang.
- Per-chunk `crc` is an Adler-32 of the decompressed chunk (SteamKit calls `Adler32.Calculate(0, ...)` — note the seed of 0, not 1). `sha` is the chunk id (SHA-1, hex-lowercased into the URL) — SK-Chunk, SK-Client.
- Steamworks semantics of the config flags: `userconfig` "cannot be overridden by an update, and it won't trigger a verification error"; `versionedconfig` is overwritten when the depot's copy changes; `InstallScript` files are signed at build time and run by the client for any app that mounts the depot — SW-Upload.
- node-steam-user also exposes branch decryption keys from beta passwords ("object mapping branch names to their decryption keys") — NSU-cdn.

### Inferences
- Adler-32 with seed 0 is a Steam quirk: Rust's `adler`/`adler32` crates start at 1, so Skiff must use a custom seed or its own 10-line implementation, or every chunk check fails.
- Request codes are tied to (app, depot, manifest, branch); since each depot manifest download needs one, fetch them just in time and refresh on 401/403 rather than prefetching for all depots.
- Skiff should cache decrypted manifests per depot (DD saves them in `.DepotDownloader/` as `<depot>_<manifest>.manifest` style files plus a `depot.config` of installed manifest ids — DD-CD `SaveManifestToFile`, `DepotConfigStore`). The previous manifest is what makes delta updates and fast verify possible.
- I did not verify whether each section's magic is followed by a uint32 length; SteamKit's deserialiser reads magic then the section, which strongly suggests `[u32 magic][u32 len][protobuf]` repeated, ending with the end magic. Check against SK-Manifest's `Deserialize` before implementing.
- Manifest signature verification: SteamKit parses the signature section but I saw no RSA verification of it in client code, so third-party clients rely on HTTPS plus per-chunk checks.

### Gaps
- The CM message name `CMsgClientGetDepotDecryptionKey` (and its response `CMsgClientGetDepotDecryptionKeyResponse`) is the SteamKit `SteamApps.GetDepotDecryptionKey` wrapper's message; I did not open the SteamApps.cs source to quote field names.
- No source on how long a manifest request code really stays valid server-side; DD's 5 minutes is a client choice.
- Valve's binary delta patches (`ContentDeltaChunks`, `GetDepotPatchInfo`, `/patch/` URLs) are not used by DD, SteamKit or node-steam-user as far as the code reviewed shows; no public description of `patch_method` values was found.

## CDN: content servers, auth tokens, chunk URLs, decryption and decompression, parallelism and lancache

### Takeaway
Get servers from the Web API `IContentServerDirectoryService/GetServersForSteamPipe` (by cell id), then `GET http(s)://{vhost}/depot/{depot}/chunk/{sha1hex}` with an optional CDN auth token query. Each chunk is AES-256 (ECB-encrypted IV in the first 16 bytes, then CBC with PKCS7), then one of three compressions: `VSZa` (Zstd), `VZa` (LZMA), or `PK\x03\x04` (ZIP). Check the length and Adler-32. DD defaults to 8 concurrent chunks; lancache is detected via DNS for `lancache.steamcontent.com`.

### Cited Findings
- Server list request: `CContentServerDirectory_GetServersForSteamPipe_Request { cell_id=1; max_servers=2 [default 20]; ip_override=3; launcher_type=4; ipv6_public=5 }` — PB-CS.
- `CContentServerDirectory_ServerInfo` fields: `type, source_id, cell_id, load, weighted_load, num_entries_in_client_list, steam_china_only, host, vhost, use_as_proxy, proxy_request_path_template, https_support, allowed_app_ids, priority_class, group` — PB-CS; SK-CSDS maps `https_support == "mandatory"` to HTTPS on port 443, else HTTP on port 80, and keeps `allowed_app_ids`, `type`, `cell_id` — SK-CSDS.
- SteamKit calls it as Web API interface `IContentServerDirectoryService`, method `GetServersForSteamPipe`, defaulting `cell_id` to the configured cell — SK-CSDS.
- Proxy servers: if `use_as_proxy` and `proxy_request_path_template` are set, the URL becomes the proxy host with `%host%` and `%path%` substituted in the template — SK-Client (`BuildCommand`).
- CDN auth token RPC: `ContentServerDirectory.GetCDNAuthToken { depot_id=1; host_name=2; app_id=3 }` → `{ string token=1; uint32 expiration_time=2 }` — PB-CS. DD caches tokens per `(depotId, host)` and appends the token as the URL query string — DD-S3, SK-Client (`Query = query`).
- 401/403 handling in DD: if a manifest or chunk request returns 403 and no token exists yet for `(depot, host)`, request a CDN auth token and retry the same server; on 401/403 otherwise, mark the connection broken; for manifests, a 401/403 or 404 then aborts ("Encountered {2} for depot manifest ... Aborting") — DD-CD.
- Chunk URL: `depot/{depotId}/chunk/{lowercase hex of chunk SHA-1}`; Content-Length must equal `cb_compressed`. Timeouts: 10 s to headers, 60 s for the body — SK-Client.
- Chunk processing: AES-256, "first 16 bytes of input is the ECB encrypted IV"; decrypt IV with ECB (no padding), then CBC with PKCS7 on the rest. Then by magic: `"VSZa"` → Zstd, `"VZa"` → LZMA (VZip), `"PK\x03\x04"` → ZIP. Check decompressed length == `cb_original` and `AdlerHash(output) == chunk.Checksum` ("wrong depot key?" on mismatch) — SK-Chunk.
- VZip framing: 2-byte header `VZ`, version byte `'a'`, 4 bytes (timestamp or CRC32), then 5 bytes of LZMA properties, raw LZMA stream; 10-byte footer = CRC32 (u32 LE) + decompressed size (i32 LE) + `zv` (0x767A) — SK-VZip.
- VZstd framing: header magic `0x615A5356` ("VSZa") + CRC32 (8 bytes total); 15-byte footer containing CRC32 (again), decompressed size (i32 LE at offset −11), unknown bytes, and `zsv` as the last three bytes; payload is a Zstd frame between them — SK-VZstd.
- node-steam-user does the same thing in JS: `CdnCompression.unzip(SteamCrypto.symmetricDecrypt(data, key))`, builds the URL from `https_support == 'mandatory'`, and uses the `vhost` (falling back to host) — NSU-cdn.
- Parallelism: DD `-max-downloads <#>` "maximum number of chunks to download concurrently. (default: 8)", and the README advises increasing it "to saturate the network more" — DD-README. DD runs files and the network chunk queue through `Parallel.ForEachAsync` with `MaxDegreeOfParallelism = Config.MaxDownloads` — DD-CD.
- `-cellid <#>` overrides the content-server cell — DD-README.
- Lancache: SteamKit resolves `lancache.steamcontent.com`; if any address is private (RFC 1918, loopback, IPv6 ULA or link-local) it sets `UseLancacheServer`. Requests then go to `http://lancache.steamcontent.com:80/{path}` with the `Host` header set to the real CDN host and `User-Agent: Valve/Steam HTTP Client 1.0`, because "User agent must match the Steam client in order for Lancache to correctly identify and cache Valve's CDN content" — SK-Lancache. DD exposes `-use-lancache` — DD-README.
- SteamPipe is HTTP-based, and files are split into "roughly one megabyte (MB) chunks", compressed and encrypted — SW-Upload.
- steamroom (Rust) uses HTTP/2 multiplexed chunk downloads rotating across a CDN server pool — [steamroom README](https://github.com/landaire/steamroom).

### Inferences
- In Rust this maps onto `aes` + `cbc`/`ecb` (RustCrypto), `lzma-rs` or `xz2` raw-LZMA1 decoding with the 5-byte props header, `zstd`, and `zip`. The decrypted plaintext is at most ~1 MiB per chunk, so a per-worker buffer pool avoids allocation churn (Skiff already cares about memory).
- Since CDN tokens are per host, rotating across many servers multiplies the token requests. Keep a small set of healthy servers per depot, and drop any that return 5xx or time out, as DD's pool does (`ReturnBrokenConnection`).
- Skiff's existing Epic engine (resumable, verify, drive choice) can probably reuse its scheduler. The Steam differences are per-chunk decrypt and decompress, the Adler check, and auth-token refresh on 403.
- Honour `allowed_app_ids` on servers. Filter out `steam_china_only` servers outside China.

### Gaps
- No Valve-published rate limits for CDN chunk requests; no source found on 429 behaviour. DD's default of 8 is the only concrete reference number.
- Token lifetime (`expiration_time`) values in practice were not measured.

## Updates and verify: delta updates, in-place patching, staging and verify

### Takeaway
Third-party clients update by diffing the old and new manifests per file, keyed by chunk SHA-1. Chunks present in both are copied locally (after an Adler check); the rest are downloaded; files missing from the new manifest are deleted. Verify means re-hashing each chunk range of the on-disk file against the manifest's Adler-32 and re-fetching mismatches. Valve's own client builds the new version "alongside the old version" and copies whole pack files when needed.

### Cited Findings
- DD keeps the previous manifest id per depot in `.DepotDownloader/depot.config` and reloads the old manifest from its cache; if old == new it reuses it — DD-CD.
- Per-file delta in DD: find the old file entry by name. If the whole-file `sha_content` matches and every chunk matches, nothing is done. Otherwise, for each new chunk, look for an old chunk with the same `ChunkID`. Matched old chunks are re-hashed on disk (`Util.AdlerHash(fsOld, len) != OldChunk.Checksum` → needs download), and unmatched chunks are queued for download — DD-CD.
- In-place rewrite: when changes are needed, DD moves the existing file into the staging dir (`File.Move(fileFinalPath, fileStagingPath)`), creates the final file with `SetLength(file.TotalSize)`, copies matched chunks from old offsets to new offsets, deletes the staging copy, then writes downloaded chunks at their offsets — DD-CD.
- New file or no old manifest: DD validates whatever exists with `Util.ValidateSteam3FileChecksums(fs, chunks ordered by offset)` and downloads only the failing chunks; a size mismatch is handled by resizing — DD-CD.
- After all depots: files present in the previous manifest but absent from the new one (and not in any other depot being downloaded) are deleted — DD-CD.
- Executable bit is set or cleared to follow `EDepotFileFlag.Executable` changes — DD-CD.
- `-validate`: "include checksum verification of files already downloaded" — DD-README.
- DD's staging directory is `<installdir>/.DepotDownloader/staging` — DD-CD (`STAGING_DIR`).
- Steamworks: "SteamPipe builds the new version alongside the old version"; games "stay available offline even after an update download has been started"; only new chunks must be downloaded; large pack files can force full-file copies, so Valve recommends keeping them at "one or two gigabytes (GB)" — SW-Upload.
- `userconfig` files don't trigger "a verification error" when they differ — SW-Upload.
- steamroom implements chunk-level delta downloads with Adler-32 comparison and a `--verify` flag — [steamroom README](https://github.com/landaire/steamroom).

### Inferences
- DD's approach breaks the game mid-update (the file is rewritten in place). Valve's "alongside the old version" approach keeps the old build playable. For Skiff (which already resumes Epic downloads) the safer design is: write changed files to a staging tree on the same filesystem, reusing chunks read from the live file, then atomically `rename` each file into place in a commit phase. Record progress so a crash can resume or roll back.
- Chunks move between files (same SHA-1 under different names). A global SHA-1 → (old file, offset) index across the whole old manifest, not just same-name files as DD does, saves more downloads on renames or repacks.
- Honour `UserConfig`/`VersionedUserConfig` flags: never overwrite `UserConfig` files on update, and skip them in verify.
- Fast verify can compare file sizes and mtimes first and fall back to per-chunk Adler; a "deep verify" can also check `sha_content` (SHA-1 of the whole file).

### Gaps
- No primary source on the official client's `steamapps/downloading/<appid>/` and `steamapps/temp/` layout, or on exactly when it uses in-place patching vs staging copies. The behaviour is widely observed, but I found no Valve doc to cite.
- Whether Valve's binary delta patches (`ContentDeltaChunks`) are served to clients in practice, and their URL form, is undocumented here.

## Install layout, appmanifest ACF, and SteamCMD

### Takeaway
Steam installs into `<library>/steamapps/common/<installdir>` and tracks each app in `steamapps/appmanifest_<appid>.acf` (KeyValues text). Fields include `StateFlags` (4 = fully installed), `buildid`, `InstalledDepots { <depot> { manifest, size[, dlcappid] } }`, `BytesToDownload`/`BytesDownloaded`, `StagingSize`. Writing a matching ACF lets an official Steam client adopt the install, which it then verifies or updates. SteamCMD can do whole installs (`+@sSteamCmdForcePlatformType windows +force_install_dir ... +login ... +app_update <id> validate`), but it is a 32-bit closed binary that needs a real login, and it gives coarse progress.

### Cited Findings
- `StateFlags "4"` appears for fully installed, idle games in many real appmanifests; a community fixer script treats anything other than 4 as needing an update and sets `StateFlags = "4"` and `StagingSize = "0"` after moving staged depots into place — [Steam forum: Shadow of War appmanifest](https://steamcommunity.com/app/356190/discussions/0/2946998508797035643); [NadnerbD gist](https://gist.github.com/NadnerbD/193484b9ac1a0b9e622feed5c332da48).
- `InstalledDepots` example: `"418031" { "manifest" "9124125246996235391" "size" "1643043886" }`, sometimes with `dlcappid` — community appmanifest examples via the search above ([Steam community threads](https://steamcommunity.com/discussions/forum/0/3004430047197048765)).
- `BytesToDownload` is read by the `game-scanner` crate as total bytes — [game-scanner acf.rs](https://docs.rs/game-scanner/1.1.4/src/game_scanner/steam/acf.rs.html).
- Tools exist that write appmanifests by hand so Steam picks up a game — [dotfloat/steam-appmanifest](https://github.com/dotfloat/steam-appmanifest/).
- SteamCMD: commands go on the command line prefixed with `+`; `force_install_dir` must be set before `app_update`; `app_update 740 validate` is the documented verify form — [Valve Developer Wiki: SteamCMD](https://developer.valvesoftware.com/wiki/SteamCMD) (page blocked to my fetcher, cited via search summary); `+@sSteamCmdForcePlatformType windows` is needed before `app_update` to fetch Windows depots on another OS ("Invalid platform" otherwise) — [Steam forum thread](https://steamcommunity.com/discussions/forum/2/358415738181589931); [example script gist](https://gist.github.com/fadookie/97a7c7fa356e8ac7de94991648f28321).
- DD does not mimic Steam's layout: default output dir `depots/`, with metadata in `.DepotDownloader/` under the install dir — DD-CD.

### Inferences
- To let an installed Steam client adopt Skiff installs: install under a Steam library (`steamapps/common/<common/installdir from appinfo>`), and write `appmanifest_<appid>.acf` with `appid`, `name`, `installdir`, `StateFlags 4`, `buildid` (from `depots/branches/<branch>/buildid`), `LastOwner` (SteamID64), `InstalledDepots` with manifest gids and sizes, and `UserConfig`/`MountedConfig` `language` and `BetaKey` if not public. Also add the library to `libraryfolders.vdf`. Steam will validate anything it does not trust. This is an inference from the observed fields, not a Valve spec, so test against a real client.
- Matching the layout costs little and gives users an exit path. A Skiff-private layout avoids Steam "fixing" files under Skiff's feet. A reasonable default is Steam-compatible paths, with the ACF written only when the user opts in.
- SteamCMD as a backend: plausible as a stopgap (it handles keys, request codes, deltas and verify), but it needs its own login session and Steam Guard, is a separate 32-bit runtime, and only reports progress as text. It also cannot share Skiff's resumable engine, drive choice or optional-parts UI at chunk level. Reimplementing gives Skiff control, and the algorithms above are small.

### Gaps
- No official Valve documentation of `appmanifest_*.acf` fields or the `StateFlags` bitmask (e.g. 2 = update required, 4 = fully installed, 1024 = update running are commonly cited, but I found no primary source in this session).
- SteamCMD licence terms for bundling with a third-party launcher were not found (Valve wiki was not fetchable).

## Extras: disk prealloc, install scripts, redistributables, shader pre-caching

### Takeaway
Sizes for prealloc come from the manifest (`cb_disk_original` total, per-file `size`); DD already does `SetLength(TotalSize)` per file. `InstallScript`-flagged files (installscript.vdf) are signed and run by the Steam client; under Proton the redist installs they list are mostly handled by Proton or not needed. Shader pre-caches (Fossilize `.foz`) are delivered by the Steam client into `steamapps/shadercache/<appid>/`; I found no evidence that they can be downloaded without the client.

### Cited Findings
- `ContentManifestMetadata.cb_disk_original` / `cb_disk_compressed` give total uncompressed and compressed sizes; `unique_chunks` gives chunk count — PB-Manifest.
- DD preallocates each file with `fs.SetLength((long)file.TotalSize)` and errors with "Failed to resize file to expected size" on failure — DD-CD.
- `InstallScript` flag (256) exists in `EDepotFileFlag` — SK-Lang; Steamworks: marking a file as `InstallScript` "will sign the file during the build process" and the client runs it for any app that mounts the depot — SW-Upload.
- Shader pre-caching downloads precompiled shader data for OpenGL and Vulkan games; Vulkan background processing uses Valve's Fossilize; files live in `steamapps/shadercache/<appid>/`, e.g. `fozpipelinesv4/steamapp_pipeline_cache.foz`, plus DXVK and GL caches — [GamingOnLinux 2020](https://gamingonlinux.com/2020/05/valve-improve-linux-vulkan-shader-pre-caching); [PC Gamer](https://pcgamer.com/steam-client-update-adds-shader-pre-caching-new-controller-features).

### Inferences
- Prealloc: check free space on the chosen drive against `cb_disk_original` for all selected depots (minus reusable bytes on update), then `fallocate` files. Using `fallocate` rather than `ftruncate` avoids sparse files and early ENOSPC surprises.
- installscript.vdf: parse it (KeyValues) and, for Proton titles, run the listed registry writes and redist installers inside the prefix only when needed. Proton's own setup already provides vcrun and DirectX, so Skiff can skip most `_CommonRedist` installs at first, then add them per game if something breaks.
- Shader caches: treat as unsupported without the Steam client. DXVK/VKD3D will build caches locally on first run, and Mesa/RADV's own on-disk cache helps.

### Gaps
- Common redistributable depot 228980 ("Steamworks Common Redistributables"): I found no primary source in this session for its depot list or for how games reference it (`depotfromapp` / `sharedinstall`), so details are unverified.
- No source on whether shader-cache depots are reachable through the normal CDN with a user's licence. I found nothing public on their app or depot ids or request path.

## Reference implementations: maturity, licence and gotchas

### Takeaway
DepotDownloader (GPL-2.0, C#) on SteamKit2 (LGPL-2.1) is the reference and is actively maintained (commits in Nov 2026). node-steam-user (MIT) has a complete cdn.js. In Rust, `steam-vent` (MIT) covers the CM protocol. Several 2026 Rust depot downloaders exist; `steamroom` (MIT OR Apache-2.0, clean-room DD reimplementation with delta and verify) looks the most complete with a permissive licence, though it is young and has few users.

### Cited Findings
- SteamRE/DepotDownloader: ~3.57k stars, GPL-2.0, last push 2026-11-29 — [GitHub API](https://api.github.com/repos/SteamRE/DepotDownloader); [repo](https://github.com/SteamRE/DepotDownloader).
- SteamRE/SteamKit (SteamKit2): ~3.25k stars, LGPL-2.1, last push 2026-11-11; it contains the CDN `Client`, `ClientLancache`, `DepotChunk`, `Server` — [repo](https://github.com/SteamRE/SteamKit).
- DoctorMcKay/node-steam-user: ~1.13k stars, MIT, last push 2025-12-04; `components/cdn.js` has `getManifest`, `getManifestRequestCode`, chunk download, a multi-server download queue, and beta branch key retrieval — [repo](https://github.com/DoctorMcKay/node-steam-user); NSU-cdn.
- Rust crates (crates.io, checked 2026-11-29):
  - `steam-vent` 0.5.0, MIT, ~14.2k downloads, repo moved to [Codeberg](https://codeberg.org/steam-vent/steam-vent) (GitHub mirror last pushed 2025-05) — [crates.io](https://crates.io/crates/steam-vent).
  - `steam-cdn` 1.0.0, Apache-2.0, ~1.9k downloads, last updated 2025-01, no repository listed — [crates.io](https://crates.io/crates/steam-cdn).
  - `steamroom` / `steamroom-client` / `steamroom-cli` 0.3.0, MIT OR Apache-2.0, created 2026-04, ~3.5k downloads — [crates.io](https://crates.io/crates/steamroom). Its README describes a "clean-room reimplementation" of DepotDownloader with anonymous, password plus Steam Guard, QR and refresh-token login; manifest diff; HTTP/2 chunk downloads; Adler-32 chunk delta; `--verify`; a daemon; and C FFI. It reports 1.4x–4.3x speedups vs DD 3.4.0 and has 186 commits and 13 stars; lancache is not mentioned — [steamroom README](https://github.com/landaire/steamroom).
  - `steamdepot` 0.3.3, LGPL-2.1-only, created 2026-02 ("CM connection, authentication, PICS, CDN, and chunk download") — [crates.io](https://crates.io/crates/steamdepot).
  - `aurelia-steam-cdn` 5.3.0, GPL-3.0-or-later, fork of steam-cdn on a steam-vent fork, created 2026-11 — [crates.io](https://crates.io/crates/aurelia-steam-cdn).
  - `steamwire` 0.1.1, LGPL-2.1-only, created 2026-11-20 ("based on SteamKit2") — [crates.io](https://crates.io/crates/steamwire).
- Gotchas confirmed in code:
  - Request codes are refreshed after 5 minutes in DD, and 0 means denied, which is typical for anonymous users on old manifests — DD-CD, DD-S3.
  - 403 → fetch a per-host CDN auth token and retry; 401/403/404 on a manifest → abort — DD-CD.
  - Low-violence depots are excluded unless asked for — DD-CD.
  - Lancache needs the Valve User-Agent and Host header — SK-Lancache.
  - The Adler-32 seed is 0 — SK-Chunk.
  - Filenames must be decrypted with the depot key before diffing — SK-Manifest.
  - Chunk Content-Length must equal `cb_compressed` — SK-Client.

### Inferences
- Licence fit for Skiff: GPL-2.0 (DD) and LGPL-2.1 (SteamKit2, steamdepot, steamwire) code should be used as a reference for algorithms, not copied, unless Skiff's licence is compatible. node-steam-user (MIT), steam-vent (MIT) and steamroom (MIT/Apache) can be read and adapted freely with attribution.
- A practical Rust path: use `steam-vent` (or Skiff's own CM client) for login, PICS, depot keys and request codes, and either depend on `steamroom` for the manifest and chunk layer or port its ideas into Skiff's existing download engine. Given Skiff already has a mature Epic engine with resume, verify and drive selection, a thin Steam "content source" (manifest parse, chunk decrypt and decompress, Adler, URL/token) on top of that engine is probably less work than adopting a whole external orchestrator.
- The 2026 Rust crates are all young (months old, low download counts, some forks of forks); none matches DD's track record. Pin versions and keep DD as the behavioural oracle in tests (download the same depot with both and compare trees).

### Gaps
- I did not audit steam-vent's current API for `GetManifestRequestCode`, `GetCDNAuthToken` or `GetDepotDecryptionKey` support, or steamroom's lancache and 403 handling in code; both READMEs are the only sources used.
- No SteamDB documentation page was consulted in this session; SteamDB's Protobufs repo was used for message definitions.
