# 0006: Sign in to Epic in the browser

| Status | Superseded in part |
| --- | --- |
| Date | 2026-11-28 |
| Revisit | If Epic offers a device-code or loopback sign-in to third-party clients |
| Amended | 2026-12-05: Skiff signs in inside the store's own browser ([0017](0017-store-web-view.md)), not the user's; no code is copied |

## Context

Epic's sign-in is a web page with its own captchas and two-factor prompts.
After signing in, the page shows an authorisation code that a client exchanges
for tokens. Heroic shows that page in its own embedded browser; legendary, a
command-line client, asks the user to copy the code from their browser. GPUI has
no web view.

## Decision

Skiff signs in on Epic's own sign-in page, shown in the store's place, in
the store's Chromium ([0017](0017-store-web-view.md)). The page ends on a
JSON answer holding the authorisation code (`/id/api/redirect`, named by
the service as the shop's `sign_in_answer`); the store's browser reads that
page's text and the window sends it to the service, which finds the code,
exchanges it for tokens and stores them. On success the store goes on to
its first page, signed in. Signing in through another site ("Sign in with
Google", Apple, Xbox, PlayStation, Nintendo, Steam, Facebook) opens that
site in the store too (`sign_in_hosts`), so it comes back to Epic there.

Until 2026-12-05 the page opened in the user's browser, and the window
asked for the code, picking it up from the clipboard; that is gone.

## Consequences

- One sign-in signs in both Skiff's account and the store: Epic's own
  "remember me" cookies live in the store's Chromium.
- Nothing is copied: no code passes through the clipboard.
- The page's text is read by Chromium, not by a script of the page's, and
  only from the answer address, in the main frame.
- Tokens never pass through the window: the window sends the page's text,
  and the service stores and refreshes the tokens.
- Signing in needs the store's Chromium, which is in Skiff's Flatpak.

## Workarounds, and what would remove them

| Workaround | Where | Remove when |
| --- | --- | --- |
| Skiff signs in as Epic's launcher, with its public client and user agent | `skiff-epic/src/auth.rs`, `client.rs` | Epic offers third-party clients their own |

## Alternatives

- **The user's browser, and the code copied back** (until 2026-12-05). One
  more step, the code passed through the clipboard, and the store stayed
  signed in apart.
- **Ask for the password in Skiff.** Epic's sign-in doesn't allow it, and
  handling store passwords directly would be worse for the user's security.
