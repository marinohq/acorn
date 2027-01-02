# How releases are signed

For maintainers, and for anyone who wants to know why an update can be trusted.

## The way of a release

```mermaid
flowchart LR
  tag([Version tag]) --> build[Build on GitHub<br/>Linux, Windows, macOS]
  build --> check[Checksums, parts list,<br/>proof of origin]
  check --> ask{A maintainer<br/>approves}
  ask --> sign[Signing job<br/>has the key]
  sign --> draft[Draft release]
  draft --> publish([A maintainer<br/>publishes])
```

Nothing is public before the last step.

**What a signature says:** our release run made this file, and a maintainer approved that run. It doesn't say that everything the build used was honest: code that got into the build is signed with the rest. The pinned versions, the weekly check for known holes and the proof of origin are there for that.

## What protects the key

| Attack | What stops it |
|---|---|
| A pull request tries to read the key | The key is in the GitHub environment `release`. Only version tags can use it, and only after a maintainer approved that run. Administrators can't skip this |
| A taken-over dependency tries to read the key | Building and signing are separate jobs. The signing job runs only bash, jq and `minisign` from Ubuntu |
| Another action is slipped in, or a new version of one we use | Only the actions we named can run, pinned to an exact commit. GitHub enforces both |
| The signing job itself is abused | It can't write to the repository or to a release |
| A version tag is moved to other code | Tags that start with `v` can't be changed or deleted |
| Somebody copies the key file | It is encrypted with a password that is kept elsewhere |
| A changed file is offered as an update | Its signature doesn't match, and the app refuses it |
| An old release with known holes is offered as new | The version is part of what is signed, and the app compares it |
| The file for another system or processor is offered | The name of the file is part of what is signed, and the app compares it |
| `latest.json`, which is not signed, is changed | It can name a version, but no text, and no address outside our releases. The app shows neither notes nor links from it. The worst it can do is to hide an update, to announce one that is then refused, or to offer a real release that is newer than the installed one but not the newest |
| A download that never ends | The app stops at 300 MB, after an hour, or after 30 seconds of silence |

`tools/sign-release.test.sh` plays the attacks on signing in every pull request, and `apps/desktop/src-tauri/src/update_attacks.rs` those on the app.

What this can't stop:

- **A maintainer's GitHub account is taken over.** With one maintainer, that account can push a version tag, approve the run and publish. So it needs a passkey or a hardware key, and a second maintainer who approves would close this.
- **Something the build uses is taken over,** as said above.

## Publish

The draft is marked as a pre-release. Apps are offered only what GitHub calls the **latest** release, so untick **Set as a pre-release** when the version is meant for everybody. Versions with a suffix, such as `1.0.0-rc.1`, are never offered.

## Make the key (once)

You need `minisign` and two USB sticks. Disconnect from the network, then:

```sh
tools/update-key.sh /path/to/first-stick /path/to/second-stick
```

It asks for a password and never shows the key. Keep the sticks in different places, and the password in a password manager. The script prints the two commands that give the key to GitHub. Run them yourself: nobody else should see the key, no assistant or chat either.

**If the key is lost,** installed apps can't be updated any more, and people have to install the next version by hand. **If it is stolen,** delete the secret on GitHub, make a new key, release a version with it, and tell people to install that one by hand.
