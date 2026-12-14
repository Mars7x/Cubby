# Steam sign-in, CM connection, licences/PICS and library metadata (for a third-party Rust client)

Scope: the path from login to a full library with metadata and art. Researched 2026-11-29. Some facts were checked live against Steam's public endpoints on that date; those are marked "(live check 2026-11-29)". Facts marked "[from prior knowledge, not re-verified]" come from my knowledge of SteamKit2 and node-steam-user. They were not confirmed against a fetched source in this session and belong to Gaps-level confidence.

Primary sources used:
- SteamKit2: https://github.com/SteamRE/SteamKit
- SteamDatabase/Protobufs: https://github.com/SteamDatabase/Protobufs. This is the canonical, auto-updated dump of the client's .proto files. Generate Rust types from here with prost.
- node-steam-session and node-steam-user (DoctorMcKay)
- Live Steam endpoints

---

## 1. Login via IAuthenticationService

### Takeaway
All modern sign-in goes through the unified `Authentication` service, with RPCs named like `Authentication.BeginAuthSessionViaCredentials#1`. You start an auth session (by password or QR), satisfy one guard (TOTP code, email code, mobile approval or email-link approval), then poll until Steam returns a JWT refresh token. Use the `SteamClient` platform type so the refresh token can log on to a CM. Access tokens are derived from the refresh token. Web cookies are `steamLoginSecure = steamid||access_token`. Since April 2025, a SteamClient token must get its cookies through an authenticated CM session (web logon), not through the plain web flow.

### Cited Findings

**Service and RPC names.** The `Authentication` service in `steammessages_auth.steamclient.proto` has these RPCs:
- GetPasswordRSAPublicKey
- BeginAuthSessionViaQR
- BeginAuthSessionViaCredentials
- PollAuthSessionStatus
- GetAuthSessionInfo
- GetAuthSessionRiskInfo
- NotifyRiskQuizResults
- UpdateAuthSessionWithMobileConfirmation
- UpdateAuthSessionWithSteamGuardCode
- GenerateAccessTokenForApp
- EnumerateTokens
- GetAuthSessionsForAccount
- RevokeToken
- RevokeRefreshToken

A separate `AuthenticationSupport` service has QueryRefreshTokensByAccount, QueryRefreshTokenByID, RevokeToken, GetTokenHistory and MarkTokenCompromised. — [steammessages_auth.steamclient.proto](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_auth.steamclient.proto)

**Enums:**
- `EAuthTokenPlatformType`: Unknown=0, SteamClient=1, WebBrowser=2, MobileApp=3, PAT=4
- `EAuthSessionGuardType`: Unknown=0, None=1, EmailCode=2, DeviceCode=3, DeviceConfirmation=4, EmailConfirmation=5, MachineToken=6, LegacyMachineAuth=7
- `ETokenRenewalType`: None=0, Allow=1

Source: [proto](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_auth.steamclient.proto)

**RSA key fetch.** `GetPasswordRSAPublicKey` takes `account_name` and returns `publickey_mod`, `publickey_exp` (both hex) and `timestamp`. SteamKit hex-decodes the modulus and exponent, RSA-encrypts the UTF-8 password with PKCS#1 v1.5 padding, and base64-encodes the result into `encrypted_password`. The `timestamp` goes into `encryption_timestamp`. — [SteamKit2 SteamAuthentication.cs](https://github.com/SteamRE/SteamKit/blob/master/SteamKit2/SteamKit2/Steam/Authentication/SteamAuthentication.cs)

**BeginAuthSessionViaCredentials request.** SteamKit sets:
- `account_name`
- `encrypted_password`
- `encryption_timestamp`
- `persistence` (`k_ESessionPersistence_Persistent` or `_Ephemeral`)
- `website_id`
- `guard_data`, a previously issued machine token (see section 5)
- `device_details`, a `CAuthentication_DeviceDetails` with `device_friendly_name`, `platform_type` and `os_type`

Source: [SteamAuthentication.cs](https://github.com/SteamRE/SteamKit/blob/master/SteamKit2/SteamKit2/Steam/Authentication/SteamAuthentication.cs)

**BeginAuthSessionViaCredentials response:**

| # | Field |
|---|---|
| 1 | `client_id` (u64) |
| 2 | `request_id` (bytes) |
| 3 | `interval` (float, poll seconds) |
| 4 | `allowed_confirmations` (repeated, each with a guard type) |
| 5 | `steamid` |
| 6 | `weak_token` |
| 7 | `agreement_session_url` |
| 8 | `extended_error_message` |

Source: [proto](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_auth.steamclient.proto)

**QR login.** `BeginAuthSessionViaQR` takes `website_id` and `device_details`. The response has `challenge_url` (field 2, rendered as a QR code) and `version` (field 6), plus `client_id`, `request_id` and `interval` as for credentials. — [proto](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_auth.steamclient.proto); [SteamAuthentication.cs](https://github.com/SteamRE/SteamKit/blob/master/SteamKit2/SteamKit2/Steam/Authentication/SteamAuthentication.cs)

In node-steam-session, `startWithQR()` resolves with `qrChallengeUrl` and begins polling immediately. `steamID` is unknown until the session succeeds. — [node-steam-session README](https://github.com/DoctorMcKay/node-steam-session)

**Polling.** `PollAuthSessionStatus` takes `client_id` and `request_id`. The response:

| # | Field | Notes |
|---|---|---|
| 1 | `new_client_id` | SteamKit replaces its client_id when this is non-zero |
| 2 | `new_challenge_url` | QR codes rotate; re-render when this changes |
| 3 | `refresh_token` | Success is signalled by a non-empty refresh_token |
| 4 | `access_token` | |
| 5 | `had_remote_interaction` | The user opened the prompt on their phone |
| 6 | `account_name` | |
| 7 | `new_guard_data` | Machine token to persist |
| 8 | `agreement_session_url` | |

Sources: [proto](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_auth.steamclient.proto); [SteamKit2 AuthSession.cs](https://github.com/SteamRE/SteamKit/blob/master/SteamKit2/SteamKit2/Steam/Authentication/AuthSession.cs)

The poll period is the server-supplied `interval`. node-steam-session waits `interval*1000` ms between polls and has a default `loginTimeout` of 30000 ms. — [node-steam-session LoginSession.ts](https://github.com/DoctorMcKay/node-steam-session/blob/master/src/LoginSession.ts)

**Guard codes.** `UpdateAuthSessionWithSteamGuardCode` takes:
1. `client_id`
2. `steamid` (fixed64)
3. `code`
4. `code_type` (EmailCode or DeviceCode)

Source: [proto](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_auth.steamclient.proto)

A wrong email code returns `InvalidLoginAuthCode` (65). A wrong TOTP code returns `TwoFactorCodeMismatch` (88). Only one of the allowed confirmations has to be satisfied. — [node-steam-session README](https://github.com/DoctorMcKay/node-steam-session)

SteamKit picks the first entry of `allowed_confirmations` as the preferred method, after sorting them as None, DeviceConfirmation, DeviceCode, EmailCode and so on. For DeviceConfirmation, the mobile-app approval, it just polls until the token arrives. For codes, it submits the code, retries on the invalid-code results, then polls. SteamKit does not implement EmailConfirmation or MachineToken. — [AuthSession.cs](https://github.com/SteamRE/SteamKit/blob/master/SteamKit2/SteamKit2/Steam/Authentication/AuthSession.cs)

**Device confirmation.** The phone approves through `UpdateAuthSessionWithMobileConfirmation`, which needs a MobileApp-audience access token, as node-steam-session's `LoginApprover` does. The desktop client only polls. — [node-steam-session README](https://github.com/DoctorMcKay/node-steam-session); [proto](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_auth.steamclient.proto)

**Platform types decide token audiences:**

| Platform | Audiences | Default transport in node-steam-session |
|---|---|---|
| SteamClient | `['web','client']` | WebSocket CM |
| WebBrowser | `['web']` | HTTPS WebAPI |
| MobileApp | `['web','mobile']` | HTTPS WebAPI |

Source: [node-steam-session README](https://github.com/DoctorMcKay/node-steam-session)

**JWT checks.** A refresh token's `aud` must contain `derive`, plus `client`, `mobile` or `web` to match the platform. Its `sub` is the SteamID64. An access token must not contain `derive`. — [LoginSession.ts](https://github.com/DoctorMcKay/node-steam-session/blob/master/src/LoginSession.ts)

**Lifetimes.** Refresh tokens are JWTs "valid for about 200 days". Read the expiry from the `exp` claim. — [node-steam-user README](https://github.com/DoctorMcKay/node-steam-user)

node-steam-session refreshes the access token when none exists or it is more than 10 minutes old before building cookies. — [LoginSession.ts](https://github.com/DoctorMcKay/node-steam-session/blob/master/src/LoginSession.ts)

Steam briefly stopped returning `access_token` in the poll response on 2023-09-12, and later reverted that. — [node-steam-session README](https://github.com/DoctorMcKay/node-steam-session)

**GenerateAccessTokenForApp.** The request has `refresh_token` (1), `steamid` (2, fixed64) and `renewal_type` (3, None or Allow). The response has `access_token` (1) and `refresh_token` (2), which is set only when Steam chose to renew. — [proto](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_auth.steamclient.proto); [SteamAuthentication.cs](https://github.com/SteamRE/SteamKit/blob/master/SteamKit2/SteamKit2/Steam/Authentication/SteamAuthentication.cs)

If a new refresh token is issued, the old one becomes invalid immediately. — [node-steam-session README](https://github.com/DoctorMcKay/node-steam-session)

node-steam-user has a `renewRefreshTokens` option. When set, each refresh-token logon tries to renew the token and emits a `refreshToken` event. — [node-steam-user README](https://github.com/DoctorMcKay/node-steam-user)

**CM logon with a token.** node-steam-user's recommended logon takes only `refreshToken`, plus optional `steamID`, `logonID`, `machineName` and `clientOS`. Do not combine it with account-name, password or code fields. — [node-steam-user README](https://github.com/DoctorMcKay/node-steam-user)

**Web cookies, web-browser and mobile tokens.** The flow:
1. POST multipart to `https://login.steampowered.com/jwt/finalizelogin` with `nonce=<refresh_token>`, `sessionid=<random 12-byte hex>` and `redir=https://steamcommunity.com/login/home/?goto=`.
2. The JSON response has a `transfer_info[]` array. POST each entry's `params` plus `steamID` to its `url`. These set cookies on store.steampowered.com, steamcommunity.com, help.steampowered.com and so on.
3. Collect the Set-Cookie headers and add a `sessionid` cookie per domain.

Source: [LoginSession.ts](https://github.com/DoctorMcKay/node-steam-session/blob/master/src/LoginSession.ts)

**Web cookies, SteamClient and mobile tokens.** The cookie is built directly as `steamLoginSecure=urlencode(steamID64 + "||" + accessToken)`. — [LoginSession.ts](https://github.com/DoctorMcKay/node-steam-session/blob/master/src/LoginSession.ts)

As of 2025-04-30, getWebCookies with a SteamClient token fails with `AccessDenied` unless it goes through an authenticated CM session. Use node-steam-user's `webLogOn()` and its `webSession` event instead. — [node-steam-session README](https://github.com/DoctorMcKay/node-steam-session)

node-steam-user logs into steamcommunity.com automatically after logon. `webLogOn()` re-creates the session when it expires. — [node-steam-user README](https://github.com/DoctorMcKay/node-steam-user)

**Deprecated logon methods.** node-steam-user deprecates logon with `webLogonToken`. Calling `logOn()` with no credentials has been deprecated since 4.27.0. Account-name/password logon still exists in node-steam-user, but internally it now runs the IAuthenticationService flow, gets a refresh token and emits `refreshToken`. — [node-steam-user README](https://github.com/DoctorMcKay/node-steam-user)

### Inferences
- **Recommended Skiff flow:**
  1. Run the auth session over the CM WebSocket, using `ServiceMethodCallFromClientNonAuthed` before logon, with `platform_type = SteamClient` and `persistence = Persistent`. Offer both QR and password.
  2. Store the refresh token and `new_guard_data` in the system keyring.
  3. Log on to the CM with the refresh token.
  4. For the store web view, get cookies by asking the authenticated CM for a web logon nonce or token. node-steam-user's `webLogOn()` does this, so read its source.
  5. Fallback: run a second, `WebBrowser`-platform auth session purely for the web view, then use finalizelogin and the transfer_info steps.
- **The token in CMsgClientLogon.** [from prior knowledge, not re-verified] It goes in `CMsgClientLogon.access_token`. Despite the field name, steam-user and SteamKit put the refresh token there. `account_name` must be set, `password` is left empty, and `should_remember_password` is set. Check `steammessages_clientserver_login.proto` and SteamKit's `SteamUser.LogOnDetails.AccessToken` to confirm.
- **The old password logon is effectively dead.** That was `CMsgClientLogon.password`, with `sha_sentryfile` / `auth_code` / `two_factor_code` and the `ClientUpdateMachineAuth` sentry exchange. Treat it as deprecated. Note that node-steam-user still accepts a SHA-1 of a sentry file as `steamGuardMachineToken`, so LegacyMachineAuth (7) exists as a migration path.
- **Embedded web view.** Inject `steamLoginSecure` (host-only, Secure, HttpOnly) plus a random `sessionid` cookie per domain, for store.steampowered.com, steamcommunity.com and checkout.steampowered.com.

### Gaps
- Access-token lifetime was not found in a primary source. It is commonly reported as about 24 hours. Read `exp` from the JWT rather than hard-coding a value.
- The exact CM web-logon message used post-2025 was not read. Candidates are `ClientRequestWebAPIAuthenticateUserNonce` and an access token for the `web` audience via GenerateAccessTokenForApp over the authed CM. Read node-steam-user `components/webapi.js` and `web.js`.
- Not researched: `website_id` values ("Client", "Store", "Community", "Mobile") and the risk-quiz and agreement_session_url flows (new-device or region confirmations).

---

## 2. CM connection

### Takeaway
Get CMs from `ISteamDirectory/GetCMListForConnect`. Today it returns both `websockets` endpoints (`*.steamserver.net:443` or `:27018`) and `netfilter` raw-TCP endpoints (`IP:27017`). WebSocket is the simplest choice for Rust: TLS is provided by WSS, and there is no Valve RSA handshake. Every message is `u32 EMsg|0x80000000`, a `u32` header length, a `CMsgProtoBufHeader`, then the protobuf body. Unified service calls ride on `ServiceMethodCallFromClient[NonAuthed]` with `target_job_name = "Service.Method#1"`. Multi messages carry gzip-compressed, length-prefixed bundles.

### Cited Findings

**Directory.** (live check 2026-11-29) `GET https://api.steampowered.com/ISteamDirectory/GetCMListForConnect/v1/?cellid=0&maxcount=N` returns `response.serverlist[]`. Each entry has:
- `endpoint`, `legacy_endpoint`
- `type`: `"websockets"` or `"netfilter"`
- `dc`, for example `iad1` or `ord1`
- `realm` (`steamglobal`)
- `load`, `wtd_load`

`cmtype=websockets` or `cmtype=netfilter` filters the list. The WebSocket entries were `cmp1-iad1.steamserver.net:443` and `cmp2-iad1.steamserver.net:27018`. The netfilter entries were `162.254.192.90:27017` and similar. — [live endpoint](https://api.steampowered.com/ISteamDirectory/GetCMListForConnect/v1/?cellid=0)

**WebSocket-only mode.** node-steam-user's `webCompatibilityMode` forces WebSockets and considers only servers on port 443, for firewall or proxy environments. The `protocol` option picks TCP, WebSocket or Auto. — [node-steam-user README](https://github.com/DoctorMcKay/node-steam-user)

**TCP framing.** Each packet is `u32 length` + `u32 magic 0x31305456` ("VT01") + the payload. — [SteamKit2 TcpConnection.cs](https://github.com/SteamRE/SteamKit/blob/master/SteamKit2/SteamKit2/Networking/Steam3/TcpConnection.cs)

**TCP encryption handshake:**
1. The server sends `ChannelEncryptRequest` with `ProtocolVersion` (1), `Universe` and a challenge of at least 16 bytes.
2. The client generates a 32-byte session key and RSA-OAEP-SHA1 encrypts `sessionKey || challenge` with the universe's public key (SubjectPublicKeyInfo format).
3. The client sends `ChannelEncryptResponse` containing the encrypted blob, its CRC32 and a u32 `0`.
4. The server replies with `ChannelEncryptResult` holding an EResult. On OK, the channel is encrypted.

Source: [SteamKit2 EnvelopeEncryptedConnection.cs](https://github.com/SteamRE/SteamKit/blob/master/SteamKit2/SteamKit2/Networking/Steam3/EnvelopeEncryptedConnection.cs)

**TCP symmetric layer.** AES-256 with the session key.
- The IV is the first 13 bytes of HMAC-SHA1 (keyed with session key bytes 0..16) over `random3 || plaintext`, followed by those 3 random bytes.
- The IV is AES-ECB encrypted with no padding and prefixed to the output.
- The payload is AES-CBC with PKCS7 padding under the plain IV.
- Decrypting reverses this and checks the HMAC in constant time.

Source: [SteamKit2 NetFilterEncryptionWithHMAC.cs](https://github.com/SteamRE/SteamKit/blob/master/SteamKit2/SteamKit2/Networking/Steam3/NetFilterEncryptionWithHMAC.cs)

**Header encoding.**
- A protobuf message is `u32 (emsg | 0x80000000)`, `u32 hdr_len`, `CMsgProtoBufHeader`, then the body.
- The header carries `client_sessionid`, `steamid`, `jobid_source` and `jobid_target`. The none-value of a job ID is `u64::MAX` (18446744073709551615).
- Before logon (`ClientHello`, `ServiceMethodCallFromClientNonAuthed`), the session id is 0 and the steamid is 0.
- The client adopts `client_sessionid` and `steamid` from the server's headers, from the logon response onwards.
- Non-protobuf messages use an "extended" header: size 36, version 2, canary 239. `ChannelEncryptResponse` uses a minimal header.

Source: [node-steam-user components/03-messages.js](https://github.com/DoctorMcKay/node-steam-user/blob/master/components/03-messages.js)

**Unified service methods.**
- Send `EMsg.ServiceMethodCallFromClient` with `target_job_name = "Interface.Method#Version"` and a fresh `jobid_source`. The request body is `C<Interface>_<Method>_Request`.
- The reply arrives as `ServiceMethodResponse` with `jobid_target` equal to your source job id. Its body is `..._Response`, and the EResult is in the header.
- `ServiceMethodCallFromClientNonAuthed` is used before logon, for example for Authentication.* over the CM.

Source: [03-messages.js](https://github.com/DoctorMcKay/node-steam-user/blob/master/components/03-messages.js)

**Multi.** `EMsg.Multi` carries `CMsgMulti`. If `size_unzipped` is set, `message_body` is gzip-compressed. The body is a sequence of `u32 LE length` + inner message, each of which is processed in order like a top-level message. — [03-messages.js](https://github.com/DoctorMcKay/node-steam-user/blob/master/components/03-messages.js)

**Heartbeat.** It is `EMsg.ClientHeartBeat` with the protobuf `CMsgClientHeartBeat`. — [03-messages.js](https://github.com/DoctorMcKay/node-steam-user/blob/master/components/03-messages.js)

### Inferences
- [from prior knowledge, not re-verified] The WebSocket URL is `wss://<endpoint>/cmsocket/`, with one binary WebSocket frame per Steam message and no VT01 header or encryption. Confirm in SteamKit `WebSocketConnection.cs` or node-steam-user `components/connection_protocols/websocket.js`.
- [from prior knowledge, not re-verified] The logon sequence:
  1. `ClientHello` with `protocol_version`.
  2. Optionally, NonAuthed Authentication calls.
  3. `ClientLogon` (`CMsgClientLogon`, EMsg 5514).
  4. `ClientLogOnResponse` (`CMsgClientLogonResponse`, EMsg 751). It carries `eresult`, `heartbeat_seconds` / `legacy_out_of_game_heartbeat_seconds` (send ClientHeartBeat at that interval), `cell_id` (reuse it for directory and CDN queries) and `client_supplied_steamid`.

  The server then pushes `ClientLicenseList`, `ClientAccountInfo`, `ClientEmailAddrInfo`, `ClientWalletInfoUpdate` and friends lists. Obtain the EMsg numbers from `enums_clientserver.proto` in SteamDatabase/Protobufs.
- **Rust prior art.** `steam-vent` (Rust) and the `vapour-protocol` crate (docs.rs shows a `pics.rs`) implement this framing. They are worth evaluating as dependencies or references before writing from scratch.
- **Use WebSocket in skiffd.** A WebSocket CM via `tokio-tungstenite` with rustls avoids implementing the Valve RSA/AES envelope. Keep TCP as an optional fallback.

### Gaps
- Did not verify the WebSocket path string, EMsg numeric values or the `CMsgClientHello.protocol_version` constant (65580-ish) from a fetched source.
- The universe RSA public key for TCP is in SteamKit `KeyDictionary.cs`; not fetched.

---

## 3. Licences, PICS and resolving the library

### Takeaway
After logon, the CM pushes `CMsgClientLicenseList`, a list of packages, each with an `access_token`, flags, billing type and owner. Resolve the packages through PICS (`ClientPICSProductInfoRequest`) to packageinfo, which is binary VDF and lists `appids`. Then request appinfo, which is text VDF, to read `common/type`, the name and the assets. Free-to-play games the user has played but holds no licence for need a different source: `IPlayerService/GetOwnedGames` with `include_played_free_games`, or `ClientGetLastPlayedTimes`.

### Cited Findings

**Product info request.** `CMsgClientPICSProductInfoRequest` fields:
- `packages` = 1 (`packageid`, `access_token`)
- `apps` = 2 (`appid`, `access_token`, `only_public_obsolete`)
- `meta_data_only` = 3
- `num_prev_failed` = 4
- `OBSOLETE_supports_package_tokens` = 5
- `sequence_number` = 6
- `single_response` = 7

Source: [steammessages_clientserver_appinfo.proto](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_clientserver_appinfo.proto)

**Product info response.** `CMsgClientPICSProductInfoResponse` fields:
- `apps` = 1: appid, change_number, missing_token, sha, buffer, only_public, size
- `unknown_appids` = 2
- `packages` = 3: packageid, change_number, missing_token, sha, buffer, size
- `unknown_packageids` = 4
- `meta_data_only` = 5
- `response_pending` = 6
- `http_min_size` = 7
- `http_host` = 8

Source: [proto](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_clientserver_appinfo.proto)

**Access tokens.** `CMsgClientPICSAccessTokenRequest` takes `packageids` and `appids`. The response returns `package_access_tokens`, `package_denied_tokens`, `app_access_tokens` and `app_denied_tokens`. — [proto](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_clientserver_appinfo.proto)

node-steam-user notes that these tokens appear to be global and not to expire. Its `getProductInfo` takes package tokens from the licence list's `access_token`. For items flagged `missing_token`, it calls `getProductAccessToken` and retries. — [node-steam-user README](https://github.com/DoctorMcKay/node-steam-user); [components/apps.js](https://github.com/DoctorMcKay/node-steam-user/blob/master/components/apps.js)

**Responses arrive in parts.** Steam may split a product info response across several messages; `response_pending` signals more to come. node-steam-user buffers until every requested ID is answered and uses a one-hour timeout. — [apps.js](https://github.com/DoctorMcKay/node-steam-user/blob/master/components/apps.js)

**Buffer formats.**
- App buffers are UTF-8 text KeyValues (VDF) with a trailing NUL. Strip it, parse, and take the `appinfo` root.
- Package buffers are binary KeyValues, parsed with `BinaryKVParser`.

Source: [apps.js](https://github.com/DoctorMcKay/node-steam-user/blob/master/components/apps.js)

**Change tracking.** `CMsgClientPICSChangesSinceRequest` takes `since_change_number`, `send_app_info_changes`, `send_package_info_changes`, `num_app_info_cached` and `num_package_info_cached`. The response has `current_change_number`, `force_full_update`, `force_full_app_update` / `force_full_package_update`, and `app_changes` / `package_changes`, each with id, change_number and needs_token. — [proto](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_clientserver_appinfo.proto)

node-steam-user polls it every 60 s by default (`changelistUpdateInterval`). — [node-steam-user README](https://github.com/DoctorMcKay/node-steam-user)

**Ownership logic** in node-steam-user:
1. Take the licences.
2. Drop the ones flagged `Expired` (the default filter).
3. Optional filters:
   - `excludeShared`: `owner_id != my account id`, which covers family sharing.
   - `excludeFree`: billing types NoCost, GuestPass, FreeOnDemand and FreeCommercialLicense.
   - `excludeExpiring`: GuestPass, or an `expirytime` on a package that isn't a free promotion.
4. Union `packageinfo.appids`, then deduplicate and sort.

Anonymous accounts own only package 17906. — [apps.js](https://github.com/DoctorMcKay/node-steam-user/blob/master/components/apps.js)

**Free licences.** `ClientRequestFreeLicense` with `appids` returns `grantedPackageIds` and `grantedAppIds`. It is rate-limited to about 50 apps per hour. — [apps.js](https://github.com/DoctorMcKay/node-steam-user/blob/master/components/apps.js); [node-steam-user README](https://github.com/DoctorMcKay/node-steam-user)

**GetOwnedGames.** `IPlayerService/GetOwnedGames` request fields:
1. `steamid`
2. `include_appinfo`
3. `include_played_free_games`
4. `appids_filter`
5. `include_free_sub`
6. `skip_unvetted_apps` (default true)
7. `language`
8. `include_extended_appinfo`
9. `include_family_licenses`
10. `include_all_free_games`

Each game in the response carries `appid`, `name`, `playtime_2weeks`, `playtime_forever`, per-OS playtime including `playtime_linux_forever` and `playtime_deck_forever`, `img_icon_url`, `rtime_last_played`, `capsule_filename`, `sort_as`, `has_workshop`, `has_market`, `has_dlc`, `content_descriptorids`, `playtime_disconnected` and `family_shared`. — [steammessages_player.steamclient.proto](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_player.steamclient.proto)

`Player.ClientGetLastPlayedTimes` (`CPlayer_GetLastPlayedTimes_Request{min_last_played}`) returns per-app `last_playtime`, `first_playtime`, total and per-OS playtime. It is callable over the CM. — [proto](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_player.steamclient.proto)

**Calling service methods over HTTPS.** Pass `input_json` (JSON object) or `input_protobuf_encoded` (base64 protobuf) to `api.steampowered.com/I<Service>/<Method>/v1`. Authenticate with `key` (a Web API key) or `access_token` (the Store and Community pages use access tokens). Not all methods accept access tokens. — [steamapi.xpaw.me](https://steamapi.xpaw.me/)

**Warning.** SteamDB's FAQ cautions against parsing the local appinfo.vdf, warning of possible automatic bans. — [SteamDB FAQ](https://steamdb.info/faq), via search snippet. The wording was not fully read.

### Inferences
- **Games versus everything else.** [from prior knowledge, not re-verified] The appinfo `common/type` values are `Game`, `Application`, `Tool`, `DLC`, `Music`, `Demo`, `Video`, `Config`, `Beta`, `Series`, `Episode`, `Hardware` and `Advertising`; match them case-insensitively. Show `Game` in the library, and `Demo` and `Application` optionally. Hide `Tool` (Proton, Steam Linux Runtime and redistributables), `DLC`, `Music` (soundtracks) and `Config`. A DLC has `common/parent` pointing at its base game. Also check `common/releasestate` and `common/oslist` (to flag Linux-native titles).
- **Library pipeline in skiffd:**
  1. Read `ClientLicenseList`.
  2. PICS packages with tokens.
  3. Collect appids.
  4. Get app tokens.
  5. PICS apps in batches, a few hundred per request.
  6. Filter by type.
  7. Cache keyed by `change_number`.
  8. Refresh using ChangesSince.

  Add F2P titles from `GetOwnedGames(include_played_free_games=true)` or `ClientGetLastPlayedTimes`, minus owned ones, then PICS them too. Use GetOwnedGames or LastPlayedTimes for playtime, which PICS does not provide.
- **GetOwnedGames on its own is a viable "lite" path.** Its limitations:
  - It returns only `name` and `img_icon_url` / `capsule_filename`; there is no type field.
  - `skip_unvetted_apps` hides some apps.
  - It does not distinguish tools reliably.
  - Family-shared games need `include_family_licenses`.
  - It needs a key or access token.

  It cannot replace PICS for install data (depots and launch configs).
- The `http_host` / `http_min_size` fields mean large appinfo buffers may be served by HTTP from a PICS CDN host using `sha`. node-steam-user does not implement this HTTP fetch, so handle a missing buffer gracefully.

### Gaps
- The exact meaning and values of `ELicenseFlags`, `EBillingType` and `EPaymentMethod` were not fetched; they are in `enums.proto` and `steammessages_clientserver.proto` (`CMsgClientLicenseList.License`).
- No primary source was found for the full appinfo schema. SteamDB app pages and the ValveResourceFormat/SteamAppInfo parser are the practical references.

---

## 4. Metadata and art

### Takeaway
Art lives on `shared.akamai.steamstatic.com/store_item_assets/steam/apps/<appid>/...`. Legacy unhashed paths, such as `library_600x900.jpg`, still resolve for older apps but 404 for many newer ones. The authoritative paths come from the hashed filenames in `IStoreBrowseService/GetItems` → `assets`, or from appinfo `common/library_assets_full`. For text, use GetItems (protobuf or JSON, batched, with no key needed) or the undocumented `store.steampowered.com/api/appdetails`, which is rate-limited.

### Cited Findings

**GetItems.** (live check 2026-11-29) `GET https://api.steampowered.com/IStoreBrowseService/GetItems/v1/?input_json={"ids":[{"appid":620}],"context":{"language":"english","country_code":"US"},"data_request":{"include_assets":true,"include_basic_info":true}}` works without a key. It must be a GET; POST returned 405.

Its `assets` object for Portal 2:
- `asset_url_format: "steam/apps/620/${FILENAME}?t=1790187113"`
- `header: "faffc0f5.../header.jpg"`
- `library_capsule: "library_600x900.jpg"` (unhashed for this old app)
- `library_capsule_2x`
- `library_hero: "a58588d8.../library_hero.jpg"`, plus `_2x`
- `main_capsule`, `small_capsule`, `hero_capsule`
- `community_icon` (hash)
- `page_background_path`
- `last_modified`

`basic_info` gives `short_description`, `publishers`, `developers` and `franchises`. The response also has `categories` (feature and controller category ids) and `best_purchase_option`. — [live endpoint](https://api.steampowered.com/IStoreBrowseService/GetItems/v1/)

**CDN behaviour** (live check 2026-11-29):
- `https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/620/a58588d857b8683f8065e55f97ab82ad8a945c51/library_hero.jpg` → 200 (hashed path).
- For Portal 2, the unhashed `library_600x900.jpg`, `library_hero.jpg` and `logo.png` under `store_item_assets/steam/apps/620/` are all 200.
- The legacy hosts `cdn.cloudflare.steamstatic.com/steam/apps/620/library_600x900.jpg` and `steamcdn-a.akamaihd.net/steam/apps/620/header.jpg` still return 200.
- For a 2025 app (3527290, PEAK), unhashed `library_hero.jpg` → 200, but unhashed `library_600x900_2x.jpg` and `logo.png` → 404. This shows that newer assets exist only at hashed paths.

Source: live checks against the CDN.

**appdetails.** `store.steampowered.com/api/appdetails?appids=620` returns `type`, `name`, `is_free`, `detailed_description`, `dlc`, and `header_image` as a full hashed URL: `https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/620/faffc0f5.../header.jpg?t=...`. (live check 2026-11-29)

**library_assets_full.** SteamDB's appinfo views show `library_assets_full`. Within it, `library_capsule` has `image` and `image2x` sub-keys keyed by language, whose values are hash-prefixed paths such as `<hash>/library_600x900.jpg`. — [SteamDB app pages, via search snippet](https://steamdb.info/app/1029690). The full structure was not fetched, so the sub-key names are partly inferred.

**Rate limits.** appdetails has no official documentation. Third-party reports put the limit at about 200 requests per 5 minutes per IP — [DEV Community](https://dev.to/agenthustler/scraping-steam-in-2026-game-details-reviews-player-counts-without-api-keys-4kk0). Another profile says about 1 request per second, after which HTTP 429 comes quickly — [apis.io](https://apis.io/rate-limits/steam/steam-rate-limits/). Both figures are unverified. Steam's Web API docs document HTTP 429 "You are being rate limited" — [Steamworks Web API overview](https://partner.steamgames.com/doc/webapi_overview/responses).

### Inferences
- **Art URL format.** Build art URLs as `https://shared.akamai.steamstatic.com/store_item_assets/` + `asset_url_format` with `${FILENAME}` replaced by the asset value.
- **Batch art lookups.** GetItems takes many ids per call. It is the efficient bulk source for art and short descriptions; prefer it over appdetails, which handles one app per call for full data.
- **Logo.** [from prior knowledge, not re-verified] appinfo `common/library_assets` has `logo_position` (pinned_position, width_pct, height_pct), which Skiff's hero and logo layout could use. `library_assets_full` also has `library_logo` and `library_header` entries. The logo is absent from GetItems' assets in the sample above, so take it from appinfo.
- **Fallbacks.** Cache by `last_modified` or the `t=` parameter. Fall back from hashed to unhashed and then to `header.jpg` when an asset is missing.

### Gaps
- No primary documentation for the exact `library_assets_full` key schema.
- No official rate-limit numbers for GetItems or appdetails.

---

## 5. Account, machine auth and concurrency

### Takeaway
Sentry files are replaced by "machine tokens": the `new_guard_data` returned by polling, sent back as `guard_data`. These matter only for email-Guard accounts; TOTP accounts don't need them. A second logon with the same account, same public IP and same `logonID` kicks the first session with `LogonSessionReplaced`. Choose a distinct `logonID` so Skiff can run alongside the official client. Only one session can be *playing* at a time; others see `playingState.blocked` and can kick the playing session.

### Cited Findings

**Machine tokens.** node-steam-session's `steamGuardMachineToken` input accepts a machine token, or a SHA-1 of a legacy sentry file. Its `steamGuardMachineToken` event fires only for SteamClient logins. WebBrowser cannot get machine tokens, and MobileApp does not support them. — [node-steam-session README](https://github.com/DoctorMcKay/node-steam-session)

node-steam-user (v4.29+) emits `machineAuthToken` for email Steam Guard accounts only, and persists it in its data directory by default. — [node-steam-user README](https://github.com/DoctorMcKay/node-steam-user)

The poll response carries `new_guard_data` (field 7). — [proto](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_auth.steamclient.proto)

**Concurrent sessions.** `logonID` is a 32-bit integer, default 0; the official client derives it from the private IP. Logging on twice to the same account from the same public IP with the same `logonID` kicks the first session with `LogonSessionReplaced`. — [node-steam-user README](https://github.com/DoctorMcKay/node-steam-user)

**Playing elsewhere.** `playingState.blocked` is true when a game is running on another logon session. `kickPlayingSession()` ends the other session. `gamesPlayed(apps, force=true)` kicks first. These are driven by `ClientPlayingSessionState`. — [node-steam-user README](https://github.com/DoctorMcKay/node-steam-user); [apps.js](https://github.com/DoctorMcKay/node-steam-user/blob/master/components/apps.js)

**Login throttling.** After a wrong 2FA code (`lastCodeWrong`), wait 30 seconds before retrying, or Steam can loop and temporarily ban the IP. — [node-steam-user README](https://github.com/DoctorMcKay/node-steam-user)

**Session management.** Refresh tokens can be listed and revoked through `Authentication.EnumerateTokens`, `RevokeToken` and `RevokeRefreshToken`. — [proto](https://github.com/SteamDatabase/Protobufs/blob/master/steam/steammessages_auth.steamclient.proto)

### Inferences
- **Coexisting with Steam.** Skiff can be logged on at the same time as the official Steam client if it uses a different `logonID`, for example a random u32 stored per install. A collision gives `LogonSessionReplaced`, which kicks one of them.
- **LoggedInElsewhere.** [from prior knowledge, not re-verified] This is EResult 6, delivered in `ClientLoggedOff`. It is what a session receives when kicked for playing elsewhere or replaced. Skiff should not auto-relogin in a loop on it.
- **Launching games.** Launching a game through the real Steam client and Steam runtime while Skiff reports `gamesPlayed` would conflict: both would claim the playing session. If Skiff launches via the official client, it should not send `ClientGamesPlayed` itself.
- **Logon throttling.** [from prior knowledge, not re-verified] Repeated logons give `RateLimitExceeded` (84) or `AccountLoginDeniedThrottle` (87). Back off for minutes, not seconds, and cache the refresh token so a password logon is rare.
- **Revocation.** A refresh token shows up in the user's "Authorized devices" list and can be revoked there. Handle `AccessDenied` / `InvalidPassword`-class EResults on token logon by sending the user back through sign-in.

### Gaps
- No primary source fetched for LoggedInElsewhere semantics, logon rate-limit EResults or their cooldown windows.
- Not determined: whether Valve's ToS or Subscriber Agreement restricts third-party CM clients. Community libraries (SteamKit, steam-user) have been used for over a decade, but this was not researched.
