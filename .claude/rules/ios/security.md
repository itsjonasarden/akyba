---
description: Secrets and safety in the iPhone app: the token, the Keychain, logs, the only way in.
paths:
  - 'ios/Akyba/Connection/**'
  - 'ios/Notifications/**'
---

# Secrets and safety

The app can type into shells on someone's Mac. Treat it like that.

- No secrets in the repository, in screenshots or in tests.
- The token a Mac gives the phone lives in the Keychain, readable only by the app and only after
  first unlock. Nowhere else.
- Never log or print terminal contents, tokens, or anything a pane showed.
- The app talks to a Mac only over Tailscale and only with that Mac's token. No other way in, no
  debug backdoor.
- Removing a Mac in the app deletes its token at once.
