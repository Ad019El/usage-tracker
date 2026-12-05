# Security policy

Tracker reads files that AI coding tools keep on your computer and renders a tray app. It has no
server, no account and no telemetry, so the attack surface is small — which is exactly why a report
is worth taking seriously.

## Reporting a vulnerability

Email **support@quietbuilds.com** with `security` in the subject. Please do not open a public issue.

Include what you can:

- the version (`tracker --version`) and your OS,
- what you expected and what happened,
- a proof of concept, if you have one.

You will get an acknowledgement within 72 hours and a decision on the fix within 7 days. If the
issue is confirmed, we will credit you in the release notes unless you prefer otherwise.

## In scope

- Parsing of files on disk (malformed input should never panic or read outside the usage fields).
- The updater: signature checking, redirect handling, and what a malicious update server could do.
- The Tauri webview boundary: anything the web UI can reach that it should not.
- The release pipeline (keys, artefacts, build trust).

## Out of scope

- The accuracy of a vendor's usage numbers.
- Anything that requires an attacker to already run code as your user.
- Denial of service on your own machine.
- Bugs in the vendor tools themselves.

## Supported versions

Only the latest release gets security fixes. There is no long-term support branch.
