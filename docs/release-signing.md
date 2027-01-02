# How releases are signed

For maintainers, and for anyone who wants to know why an update can be trusted.

## The way of a release

```mermaid
flowchart LR
  tag([Version tag]) --> build[Build on GitHub<br/>Linux, Windows, macOS]
  build --> check[Checksums, parts list,<br/>proof of origin]
  check --> draft[Draft release]
  check --> ask{A maintainer<br/>checks and approves}
  ask --> sign[Signing job<br/>has the key]
  sign --> draft
  draft --> publish([A maintainer<br/>publishes])
```

Nothing is public before the last step. The jobs that build and list the parts run the code of others, so they can't write to a release. Two small jobs that run only programs of GitHub put the files there.

**What a signature says:** our release run made this file, and a maintainer approved that run. It doesn't say that everything the build used was honest: code that got into the build is signed with the rest. The pinned versions, the weekly check for known holes and the proof of origin are there for that.

## What protects the key

| Attack | What stops it |
|---|---|
| A pull request tries to read the key | The key is in the GitHub environment `release`. Only version tags can use it, and only after a maintainer approved that run. GitHub offers administrators no button to skip this, but somebody who can change the settings can also change this one |
| A taken-over dependency tries to read the key | Building and signing are separate jobs. The signing job runs only bash, jq and `minisign` from Ubuntu |
| A taken-over dependency tries to change a release | It runs in jobs without the right to write |
| Somebody tags a commit with a changed workflow that shows the key | That run also waits for the approval. This is why [what to check before it](#before-you-approve) matters: a tag can be on any commit |
| Another action is slipped in, or a new version of one we use | Only actions of GitHub and those we named can run, pinned to an exact commit. GitHub enforces both |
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

- **The GitHub account of an administrator is taken over.** It can push a version tag, change the settings, approve the run and publish. So every administrator needs a passkey or a hardware key. A second person who has to approve makes it harder.
- **Somebody hides that there is a newer version.** The list of updates isn't signed and has no end date, so Acorn can only say what GitHub offers. The releases page shows the same list.
- **Something the build uses is taken over,** as said above.

## Before you approve

GitHub asks once per release. The approval hands the key to what is in the **tagged commit**, so look at that commit and not only at the name of the tag:

1. You or another maintainer made this tag, and you know why.
2. Its commit is on `main`: `git fetch origin main && git merge-base --is-ancestor <tag> origin/main && echo yes`
3. Nothing surprises you in `git diff <last tag>..<tag> -- .github tools apps/desktop/src-tauri/update.pub`
4. All checks of that commit are green.

If one of these fails, reject the run. Delete nothing, and find out who made the tag.

## Publish

Wait for the last job, **add the list of updates to the draft**: without `latest.json`, apps are told that there is no update.

The draft is marked as a pre-release. Apps are offered only what GitHub calls the **latest** release, so untick **Set as a pre-release** when the version is meant for everybody. Versions with a suffix, such as `1.0.0-rc.1`, are never offered.

## Make the key (once)

You need `minisign` and two USB sticks. Disconnect from the network, then:

```sh
tools/update-key.sh /path/to/first-stick /path/to/second-stick
```

It asks for a password and never shows the key. Then connect again. Keep the sticks in different places, and the password in a password manager. The script prints the two commands that give the key to GitHub. Run them yourself: nobody else should see the key, no assistant or chat either.

**If the key is lost,** installed apps can't be updated any more, and people have to install the next version by hand. **If it is stolen,** delete the secret on GitHub, delete `update.pub` (don't rename it, the steps below are for a planned change), make a new key, release a version with it, and tell people to install that one by hand. Until they do, their app goes on trusting the stolen key.

## Change the key

Installed apps know only one key. So the release that brings the new one is signed with the old one:

1. Rename `apps/desktop/src-tauri/update.pub` to `update.before.pub`, run `tools/update-key.sh` with two empty folders, and commit both files. Don't change the secrets on GitHub yet.
2. Release, exactly once. The signing job uses `update.before.pub` while it exists, and stops if it doesn't fit the secret. Do step 3 before the next release, also before a small fix: who took this one trusts only the new key.
3. Afterwards put the new key and its password into the secrets, and delete `update.before.pub`. From then on everything is signed with the new key.

Who skips the release of step 2 has to install a later one by hand, so leave some months between it and the next ones if you can, and say so in the notes.
