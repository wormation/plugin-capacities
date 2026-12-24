# Upgrading

| Installed version | Nodes in your flows | Guide |
|---|---|---|
| 2.0.0 | Capacities (`capacities.api`) | [From 2.0.0 to 2.1.0](#from-200-to-210) |
| 1.0.0 | Capacities Read, Capacities Write | [From 1.0.0 to 2.0.0](1.0-to-2.0.md) |
| 0.1.0 or 0.1.1 | Capacities (`capacities.write`) | [From 0.1.x to 2.0.0](0.1-to-2.0.md) |

Existing nodes keep running while their plugin version stays enabled.

## From 2.0.0 to 2.1.0

1. Upgrade the server, all workers and the Admin UI to Wormation 0.62.0 or later.
2. Install 2.1.0 beside 2.0.0. Approve the host and credential type, reuse the existing
   account and review [lookup permissions](../getting-started.md#find-ids) for this version.
3. Use **Preview upgrade** on a draft and select 2.1.0. Check the account and IDs,
   apply the upgrade and test a read before publishing. The new helper is optional.
4. To turn off lookups, revoke their permissions. To roll back the node, restore
   and publish the previous flow version. Check for completed writes before retrying.
