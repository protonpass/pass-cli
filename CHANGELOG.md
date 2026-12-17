<!--
## Unreleased
### Features :tada:
### Fixes :bug:
### Other
-->

## 2.8.2 (2026-12-17)

## Features :tada:

- ML-DSA SSH key support

## Fixes :bug:

- Fix session lock issues.
- Fix updating login item urls on the CLI not reflecting properly on other clients.

## Other

- Upgraded dependencies.

## 2.8.1 (2026-12-04)

## Fixes :bug:

- Fix PAT sessions not being able to access items that were inside a folder.

## Other

- Upgraded network dependency to `muon 7` with better support for concurrent sessions.

## 2.8.0 (2026-11-30)

## Features :tada:

- Add `pass-cli organization` command namespace for organization admin commands.
- Add `pass-cli organization group list` command for lising organization groups.
- :warning: Deprecate `pass-cli user generate-report` in favour of `pass-cli organization generate-user-report` command.
- Add `pass-cli item attachment list` for listing attachments linked to an item.
- Add `pass-cli item attachment upload` for uploading attachments to an item.

## Other

- Dependency upgrades.

## 2.7.1 (2026-11-16)

### Features :tada:

- Add last use time for items in `item view` and `item list` commands

### Fixes :bug:

- Fix the `brew upgrade` instructions
- Improve session lock commands which could sometimes cause the CLI reporting a session as locked when it was not

### Other

- Upgraded dependencies
- Upgraded network dependency to `muon 6`
- Updated code to rust 1.100

## 2.7.0 (2026-11-03)

### Features :tada:

- Add support for ECDSA P384 keys in the `ssh-agent`
- Allow more destinations for the `item move` command to be able to move items to folders

### Other

- Add docs for the `user generate-report` command for business organizations


## 2.6.0 (2026-10-27)

### Features :tada:

- Improve performance of `pass-cli run` and `pass-cli inject` with many secret references
- Allow extra fields on `pass-cli item create` via template and `pass-cli item update`

### Other

- Dependency upgrades.

## 2.5.1 (2026-10-21)

### Other

- Upgrade network dependency to `muon 5`.

## 2.5.0 (2026-10-19)

### Breaking :warning:

- Login with credentials has been removed, only web login and login via PAT is supported now.

### Features :tada:

- Allow HTML export for offline use / archival.
- Add support for non-ascii characters in secret references.
- Add support for folders.
- Improved search performance.

### Fixes :bug:

- Mode parsing for `pass-cli inject` in octal representation.

### Other

- Upgraded dependencies.

## 2.4.2 (2026-10-01)

### Fixes

- Improved support for `HTTP_PROXY` and `HTTPS_PROXY`.

### Other

- Upgraded network dependency to `muon 3`.

## 2.4.1 (2026-09-21)

### Other

- Upgraded dependencies.

## 2.4.0 (2026-09-21)

### Features :tada:

- Add `user generate-report` command to generate a report on users in a B2B organization.
- Allow to lock `ssh-agent` with a password with `ssh-add -X` and `ssh-add -x`.

### Fixes :bug:

- Return the right status code for unknown/unhandled SSH commands on ssh-agent.
- Other fixes for the SSH agent.
- Add missing preflight checks for operations running with an `agent` token.
- Bug that could cause multiple replacements on `pass-cli inject` templates.

### Other

- Upgraded dependencies.
- Upgraded network dependency to `muon 3`.
- Adapted code to rust 1.98.
- Improved handling of symlink paths.

## 2.3.3 (2026-08-25)

### Fixes :bug:

- Bug that showed an Agent session as owner of a Share.
- Bad socket paths for windows SSH agents.
- SSH agent answering bad codes for unhandled SSH commands.

## 2.3.2 (2026-08-14)

### Other

- Improve secret reference parsing.
- Improve windows update process.

## 2.3.1 (2026-08-12)

### Fixes :bug:

- Fix stream handling (`stdout` and `stderr`) for `pass-cli run`.

## 2.3.0 (2026-08-11)

### Features :tada:

- Add support for Proton second password.

## 2.2.6 (2026-08-10)

### Fixes :bug:

- Prevent PAT sessions from enabling session lock with a meaningful message.
- Request confirmation of session lock code when enabling it.

### Other

- Reverted back macOS keychain to previous lock behaviour.
- Dependency upgrades.

## 2.2.5 (2026-08-05)

### Fixes :bug:

- Fix permissions for file creation for the ssh agent files.

### Other

- Dependency upgrades.

## 2.2.4 (2026-07-31)

### Features :tada:

- PAT and Agent expiration can now be granted for 1h.

### Fixes :bug:

- Fix permissions for file creation for the locally encrypted db.

### Other

- Documentation fixes.
- Removal of `pass-cli test`.

## 2.2.3 (2026-07-10)

### Features :tada:

- `pass-cli` now checks organization policies locally before performing operations.

### Fixes :bug:

- Some fixes and improvements regarding parsing and memory handling.
- Added some aliases for some commands.

### Other

- `item list` now supports VAULT_NAME as positional argument or as `--` argument.
- Dependency upgrades.

## 2.2.2 (2026-07-02)

### Features :tada:

- Add `pass-cli session lock` to lock the current session immediately (requires an existing lock).
- Show whether the current session has a lock in the output of `pass-cli info`.
- Allow to update timestamp fields on items.

### Other

- Rename `pass-cli session lock` to `pass-cli session create-lock`. The `lock` subcommand now locks an already-created lock immediately.

## 2.2.1 (2026-06-29)

### Fixes :bug:

- Fix a bug that stored agent audit logs on a wrong format.

### Other

- Dependency upgrades.

## 2.2.0 (2026-06-25)

### Features :tada:

- Allow for session lock on the CLI via `pass-cli session [lock/unlock]`.
- Allow for `?totp=uri` and `?totp=code` querystring parameters on secret references for TOTP fields.

### Fixes :bug:

- Improve SSH Agent handling of deleted vaults.
- Print the invite token in the JSON output of `pass-cli invite list`.

### Other

- Add a `Developer resources` section on the docs.

## 2.1.4 (2026-06-15)

### Fixes :bug:

- Make section name a part of the secret reference path to allow for disambiguation.
- Add support for Identity items extra sections fields.
- During `pass-cli run`, mask secret values coming from secret references specified in `.env` files.

## 2.1.3 (2026-06-12)

### Fixes :bug:

- Enforce signature verification upon data decryption in some code paths.
- Make `ssh-agent` more resilient.

### Other

- Upgraded dependencies.

## 2.1.2 (2026-05-29)

### Other

- Source code is open sourced.

## 2.1.1 (2026-05-27)

### Other

- Check for new user keys.

## 2.1.0 (2026-05-20)

### Features :tada:

- Agent mode: Agents need to provide reasons on what actions they perform. Users can monitor those actions.

## 2.0.3 (2026-05-19)

### Fixes :bug:

- Add `--show-secrets` flag to list items with secrets.
- Catch error message for 400 response when doing updates.
- Skip production information in the `info` command.

### Other

- Upgrade keyring dependencies to 1.0.0.
- Updated dependencies.

## 2.0.2 (2026-04-23)

### Other

- Dependency upgrades.
- `pass-cli` is back to homebrew as a `formula` instead of a `cask` due to notarization issues upon install.

## 2.0.1 (2026-04-22)

### Fixes :bug:

- Improved session persistance to avoid bugs that prevented logged-in sessions from performing requests.
- Now `pass-cli` is available as a homebrew `cask` rather than a `formula` and offers Linux variants.

## 2.0.0 (2026-04-13)

### Features :tada:

- Migration to `muon v2` for better and more stable networking and session management.

## 1.10.0 (2026-04-08)

### Features :tada:

- Personal Access Token support.

## 1.9.0 (2026-03-23)

### Features :tada:

- Support for `ssh-agent daemon` to have the SSH agent run in the background.

### Fixes :bug:

- Improve invite acceptance flow.
- Allow to print SSH Key keys with `private key` and `public key` field specifiers.

### Other

- Updated dependencies.
- Fixed docs typos.

## 1.8.0 (2026-03-23)

### Features :tada:

- Support for Linux DBUS integration.

### Other

- Updated dependencies.

## 1.7.0 (2026-03-18)

### Features :tada:

- Add support for PKCS#8 SSH keys in the SSH agent.

### Fixes :bug:

- `pass-cli run` with env files now doesn't drop values that are not pass secret references.

### Other

- Updated dependencies.
- Improved local secret key storage in system keyrings.

## 1.6.1 (2026-03-10)

### Other

- Fixed codesign of macOS binaries.

## 1.6.0 (2026-03-09)

### Features :tada:

- CLI flag completion for Bash/Zsh/Fish (Thanks to @vichid for the contribution)

### Fixes :bug:

- Fix support for RSA4096 keys in the SSH agent

## 1.5.2 (2026-02-23)

### Fixes :bug:

- Add missing DLL for Windows installs

## 1.5.1 (2026-02-19)

### Other

- Improved behaviour on session expiration

## 1.5.0 (2026-02-18)

### Features :tada:

- Offer `ssh-agent debug` command to debug whether the items of a vault can be used as SSH keys
- Improvements on crypto dependencies

## 1.4.3 (2026-02-09)

### Other

- Renamed internal config variables to avoid clashing with commonly defined variables (`ENVIRONMENT`)

## 1.4.2 (2026-02-04)

### Other

- Improvements on permission handling
- Add modify time to `item view` in JSON output format

## 1.4.1 (2026-01-21)

### Fixes :bug:

- Fixed `pass-cli item update` duplicating custom fields when updating an item

## 1.4.0 (2026-01-20)

### Features :tada:

- Added `pass-cli settings` to set default values for vault and output format

## 1.3.5 (2026-01-12)

### Other

- Make `pass-cli info` capable of printing the output in JSON format

## 1.3.4 (2026-01-12)

### Other

- Improve windows SSH agent messages and documentation

## 1.3.3 (2026-01-09)

### Other

- Offer `--capitalize` alongside `--capitalise` for `password generate passphrase`
- Documentation fixes

## 1.3.2 (2025-12-18)

### Features :tada:

- `ssh-agent`: now supports ssh certificates added via `ssh-add`

### Bug fixes :bug:

- Fix `pass-cli login` command for users created with non-proton accounts

## 1.3.1 (2025-12-17)

### Bug fixes :bug:

- Fix `pass-cli info` command for users created with non-proton accounts

## 1.3.0 (2025-12-16)

### Features :tada:

- Allow `ssh-agent` to create identities based on imported keys

### Bug fixes :bug:

- `pass-cli run` now supports secret references with spaces in the components
- Fix for some users getting errors when running `pass-cli info`

### Other

- Documentation fixes
