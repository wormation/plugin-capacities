# Capacities for Wormation

Read and write your [Capacities](https://capacities.io) space from Wormation workflows:
add to your daily note, create and update tasks, read pages, and search your notes.

One **Capacities** node covers everything. Choose a **Resource**, then an **Operation**:

| Resource | Operations |
|---|---|
| Space | Get Space, Get Structures, Browse by Name or ID |
| Objects | Search, Get, Get as Markdown, five lists, Create, Update, Delete, Restore from Trash |
| Tasks | Create Task, Update Task |
| Blocks | Append to Object, Replace, Delete with Children |
| Daily notes | Append to Daily Note |
| Web links | Save Web Link |

In a saved flow, use **Look up** to pick an object type, collection, property or tag
by name. For example, select **Objects → List by Collection**, choose the **Book**
object type, then pick **Favorites**. You can also paste an ID or use a template.

An operation that returns a list emits one item per result, so the next node can use
`{{ $json.id }}` and `{{ $json.title }}` directly.

Set properties by name with plain values. The node looks up the IDs and types:

```json
{"Status": "In progress", "Due date": "2027-01-15", "Pages": 320}
```

## Quick start

Version 2.1.0 needs Wormation **0.62.0 or later** and a Capacities API token.

1. In **Admin settings → Plugins**, install `wormation/plugin-capacities` from the
   Marketplace or upload a `.wormation-plugin` file. Approve the host `api.capacities.io`
   and the **Capacities** credential type. Review and approve the optional
   [lookups](docs/getting-started.md#find-ids) you want editors to use.
2. Under **Credentials → Capacities**, save your API token.
3. Import [append-to-daily-note.json](docs/workflows/append-to-daily-note.json) with
   **Flows → Import JSON** and select your account in the Capacities node.
4. Run the flow. The text appears in today's daily note.

[Getting started](docs/getting-started.md) explains each step and how to find IDs.

## Example workflows

| I want to… | Import |
|---|---|
| [Append text to the daily note](docs/workflows/README.md#append-text-to-the-daily-note) | [append-to-daily-note.json](docs/workflows/append-to-daily-note.json) |
| [Create a task from Markdown](docs/workflows/README.md#create-a-task-from-markdown) | [create-task.json](docs/workflows/create-task.json) |
| [Update an existing task](docs/workflows/README.md#update-an-existing-task) | [update-task.json](docs/workflows/update-task.json) |
| [Read a page or another object](docs/workflows/README.md#read-a-page-or-another-object) | [read-object.json](docs/workflows/read-object.json) |
| [List objects](docs/workflows/README.md#list-objects) | [list-objects.json](docs/workflows/list-objects.json) |
| [Find information](docs/workflows/README.md#find-information) | [find-information.json](docs/workflows/find-information.json) |
| [Search](docs/workflows/README.md#search) | [search.json](docs/workflows/search.json) |

## Documentation

- [Getting started](docs/getting-started.md): install, connect, find IDs
- [Example workflows](docs/workflows/README.md): seven common tasks, step by step
- [Operations](docs/operations.md): settings and output of every operation
- [Limits and retries](docs/limits-and-retries.md): rate limits, batches, safe repeats
- [Upgrading](docs/upgrading/README.md): move existing flows to 2.1.0
- [Development](docs/development.md): build, test and package the plugin

## Upgrading

Use **Preview upgrade** for 2.0.0 nodes. For the older **Capacities Read** and
**Capacities Write** nodes, follow the [upgrade guide](docs/upgrading/README.md).
