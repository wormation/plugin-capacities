# Getting started

## Install

Use Wormation server, workers and Admin UI **0.53.0 or later** with protocol 0.3.0
active. Older versions reject the package.

1. In **Admin settings → Plugins**, install `wormation/plugin-capacities` from the
   Marketplace, or click **Upload package** and select a `.wormation-plugin` file.
2. In the **Enable** dialog, approve `api.capacities.io` and the **Capacities** credential
   type. To keep a compatible account from an earlier version, select it under **Reuse
   existing credentials**. Click **Enable**.
3. Reload the editor. The **Capacities** node is under **Integrations**.

## Connect your space

1. In Capacities, open **Settings → Capacities API** and create a token for your space.
   Choose `api:read` to read. Add `api:write` only if your workflows change something.
2. In Wormation, save the token under **Credentials → Capacities**.
3. Add a **Capacities** node to a flow and select the account.

A token belongs to one space. For several spaces, save one account per space.

## Optional: check the space before writing

A token belongs to one space, so writes always go there. If you use several accounts,
enter a **Space ID** as a safeguard against selecting the wrong one. The node then checks
the token once per run and writes nothing if the space is a different one.

To find the ID, run **Space → Get Space** and copy `id` from the output.

The check can't be combined with property names, status names or plain values. Leave
**Space ID** empty to use those. See [Properties](operations.md#properties).

## Find IDs

**From Capacities:** open an object and choose **⋯ → Copy object reference**. You can paste
the reference, `capacities://<space>/<object>`, into every **Object ID** field.

**From Wormation:** choose **Space → Browse by Name or ID** to look up IDs. Set **Browse** to what you need:

| Browse | Use it to find | Find by name |
|---|---|---|
| Objects | Pages, tasks and other objects | A name, or leave blank and enter an object type ID |
| Tags | Tag IDs | Optional |
| Object types (structures) | IDs of built-in and your own object types | Optional |
| Collections | Collection IDs | Optional |
| Properties | Property IDs, their type and label options | Optional; enter an object type ID to narrow the list |

Each match is one item with `id` and `title`. To continue with a single match, enter its
exact name or ID in **Select one result**. The node fails if nothing matches or if two
matches have the same name. For scheduled writes, prefer an ID, because names can change.

Common built-in object types:

| Object type | ID |
|---|---|
| Page | `RootPage` |
| Task | `RootTask` |
| Tag | `RootTag` |
| Daily note | `RootDailyNote` |

Your own object types have a UUID. Browse **Object types (structures)** to find it.

Next: try the [example workflows](workflows/README.md).
