# Security policy

## Supported versions

Only the latest release gets security fixes.

## Report a security problem

Please don't open a public issue for it. Report it privately; only you and PhantomPtr can see the report:

1. Open **[Report a security problem](https://github.com/phantomptr/ns2bench/security/advisories/new)** and sign in to GitHub.
2. Give it a short title, and say what someone could do with the problem.
3. Write down the steps to repeat it, your NS2Bench version and your system.
4. Click **Submit report**.

**No GitHub account?** Tell PhantomPtr on [UndefinedLab Discord](https://discord.gg/fzK3xddtrM) that you found a security problem in NS2Bench.
Say only that, without details; you'll get a private way to send them.

**What happens next:** you'll get an answer within a few days, in the report itself. Once the problem is confirmed, the fix
goes into a new release. Please keep the details to yourself until that release is out. After that the report is published, with
your name if you like.

### Private report or normal issue?

| What you found | Where it goes |
|---|---|
| Someone can control NS2Bench or read its data without your permission | Private report |
| The console can reach the internet although NS2Bench should keep it offline | Private report |
| A token or other private data shows up in a log or bug report | Private report |
| An update or download that isn't the real one gets accepted | Private report |
| A crash, no picture, no sound, or presses that don't arrive | [Normal issue](https://github.com/phantomptr/ns2bench/issues/new/choose) |
| You're not sure | Private report |

## Scope and trust model

- The engine listens on `127.0.0.1:7630` by default. Binding to another address requires
  an API token. Browser requests from other sites and DNS-rebinding host names are refused.
- The input device (NS2Bench Bridge) accepts one authenticated host on its management
  link. Keep that link private (a cable, USB network or an isolated LAN).
- The offline network service never forwards, NATs or proxies traffic and answers DNS
  only for the console's connectivity test. A change that could give the console
  internet access is a security bug.
- Desktop updates are downloaded only from this repository's GitHub releases and must
  match the SHA-256 in the release manifest.
