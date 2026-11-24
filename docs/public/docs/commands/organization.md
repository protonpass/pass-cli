# `organization` command

Organization operations in Proton Pass.

## Synopsis

```bash
pass-cli organization group list [--output human|json]
pass-cli organization generate-user-report [--output human|json]
```

## Description

The `organization` command groups operations available to organizations on a business plan.

### group list

List the groups of your organization, with their ID, name and internal group address.

This command is only available on business plans and only to organization admins.

**Options:**

- `--output FORMAT` - Output format: `human` (default) or `json`

**Examples:**

```bash
pass-cli organization group list
```

Human output prints one group per line as `- [GROUP_ID] NAME | ADDRESS`. Groups without an address show `-`.

```bash
pass-cli organization group list --output json
```

```json
{
  "groups": [
    {
      "id": "group789",
      "name": "Engineering",
      "email": "engineering@company.com"
    }
  ]
}
```

To share a vault or item with a group, see [`vault share`](vault.md#share) and [`item share`](item.md#share).

### generate-user-report

Generate a report on usage and security metrics for members of your organization.

```bash
pass-cli organization generate-user-report [--output FORMAT]
```

See [organization generate-user-report](generate-user-report.md) for options and output examples. This replaces the deprecated `pass-cli user generate-report`.
