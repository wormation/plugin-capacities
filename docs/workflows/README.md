# Example workflows

Each example is a small flow that you can import, run and extend.

| Task | File | Changes your space |
|---|---|---|
| [Append text to the daily note](#append-text-to-the-daily-note) | [append-to-daily-note.json](append-to-daily-note.json) | Yes |
| [Create a task from Markdown](#create-a-task-from-markdown) | [create-task.json](create-task.json) | Yes |
| [Update an existing task](#update-an-existing-task) | [update-task.json](update-task.json) | Yes |
| [Read a page or another object](#read-a-page-or-another-object) | [read-object.json](read-object.json) | No |
| [List objects](#list-objects) | [list-objects.json](list-objects.json) | No |
| [Find information](#find-information) | [find-information.json](find-information.json) | No |
| [Search](#search) | [search.json](search.json) | No |

## Import an example

1. [Install the plugin and save an account](../getting-started.md).
2. Download the JSON file and open **Flows → Import JSON**. The flow is imported as an
   inactive draft.
3. Select your account in every Capacities node.
4. Change the sample values in the **Edit Fields** node after Start, then run the flow.

The files belong to a specific plugin build. If Wormation reports an unknown node type,
use the files from the release you installed, or build the flow by hand from the steps
below.

To use an example for real, replace **Start** and **Edit Fields** with your own trigger,
such as a webhook, schedule or form, and map its fields.

## Append text to the daily note

[append-to-daily-note.json](append-to-daily-note.json) ·
Start → Edit Fields (`note`) → Capacities (`append`)

| Setting | Value |
|---|---|
| Resource → Operation | Daily notes → Append to Daily Note |
| Markdown | `{{ $json.markdown }}` |

Output:

```json
{"status": "accepted"}
```

`accepted` means that Capacities took the text and adds it in the background.

**Variations**

- **Another day:** set **Date** to `2027-01-15` or an expression.
- **No time heading:** enable **Omit timestamp heading**.

## Create a task from Markdown

[create-task.json](create-task.json) ·
Start → Edit Fields (`task`) → Capacities (`create`) → Capacities (`notes`)

**1. Create the task** (`create`)

| Setting | Value |
|---|---|
| Resource → Operation | Tasks → Create Task |
| Title | `{{ $json.title }}` |
| Status | `{{ $json.status }}`, such as `Not started` |
| Date | `{{ $json.date }}`, such as `2027-01-15` |

Use a status name from your space. If it doesn't exist, no task is created and the error
lists the available ones.

**2. Add the Markdown notes** (`notes`)

| Setting | Value |
|---|---|
| Resource → Operation | Blocks → Append to Object |
| Object ID | `{{ $json.id }}` |
| Markdown | `{{ $('task').item.notes }}` |

`$('task')` refers to the Edit Fields node by its ID.

**Variations**

- **Your own properties:** enter them by name in **Properties**, such as
  `{"Project": "<object ID>", "Effort": 3}`.
- **No duplicate tasks:** if the flow can run twice for the same input, set an
  **Idempotency key** on both nodes, such as `task-{{ $json.orderId }}` and
  `notes-{{ $('task').item.orderId }}`. Capacities remembers it for 24 hours. See
  [Limits and retries](../limits-and-retries.md#repeat-a-write-safely).
- **Another object type:** use **Objects → Create with Properties** with `RootPage` or your
  own type's ID, or **Objects → Create from Markdown** for a page from one Markdown text.

## Update an existing task

[update-task.json](update-task.json) ·
Start → Edit Fields (`change`) → Capacities (`find`) → Capacities (`update`) → Capacities (`notes`)

This flow finds a task by its title, sets its status and adds a note.

**1. Find the task** (`find`)

| Setting | Value |
|---|---|
| Resource → Operation | Space → Browse by Name or ID |
| Browse | Objects |
| Find by name | `{{ $json.title }}` |
| Object type ID | `RootTask` |
| Select one result | `{{ $json.title }}` |

The title must match exactly, apart from upper and lower case. The flow stops before any
change if no task or more than one task matches. If you already know the task's ID, skip
this node.

**2. Change the status** (`update`)

| Setting | Value |
|---|---|
| Resource → Operation | Tasks → Update Task |
| Object ID | `{{ $json.id }}` |
| Status | `{{ $('change').item.status }}`, such as `Done` |

Fields that you leave empty stay as they are.

**3. Add a note** (`notes`)

| Setting | Value |
|---|---|
| Resource → Operation | Blocks → Append to Object |
| Object ID | `{{ $json.id }}` |
| Markdown | `{{ $('change').item.note }}` |

**Variations**

- **New title or date:** fill in **Title** or **Date**.
- **Clear the date:** enter `{"date": null}` in **Properties**.
- **See all statuses:** run **Space → Browse by Name or ID** with Browse **Properties**,
  Object type ID `RootTask` and Select one result `status`. They are under `labelSet`.

## Read a page or another object

[read-object.json](read-object.json) ·
Start → Edit Fields (`page`) → Capacities (`find`) → Capacities (`read`)

**1. Find the object** (`find`)

| Setting | Value |
|---|---|
| Resource → Operation | Space → Browse by Name or ID |
| Browse | Objects |
| Find by name | `{{ $json.title }}` |
| Select one result | `{{ $json.title }}` |

To search one object type only, enter its ID in **Object type ID**, for example `RootPage`.

**2. Read its content** (`read`)

| Setting | Value |
|---|---|
| Resource → Operation | Objects → Get as Markdown |
| Object ID | `{{ $json.id }}` |

Output:

```json
{"id": "<object UUID>", "structureId": "RootPage", "markdown": "Text of the page…"}
```

Use `{{ $json.markdown }}` in the next node, such as an email or an AI step.

**Variations**

- **Known ID:** remove `find` and enter the ID in `read`.
- **Properties and blocks as JSON:** use **Objects → Get** instead.
- **What links here:** use **Objects → List Backlinks** with the same ID.

## List objects

[list-objects.json](list-objects.json) ·
Start → Capacities (`list`) → Edit Fields (`fields`)

| Setting | Value |
|---|---|
| Resource → Operation | Objects → List by Structure |
| Structure ID | `RootPage` |
| Page size | `100` |

Each page is one item. The last node keeps only its `id` and `title`:

```json
[
  {"id": "<object UUID>", "title": "Project Alpha"},
  {"id": "<object UUID>", "title": "Project Alpha kickoff"}
]
```

**Variations**

| List | Operation | Settings |
|---|---|---|
| Tasks | List by Structure | Structure ID `RootTask` |
| Objects with a tag | List by Tag | Tag ID from **Browse → Tags** |
| Objects in a collection | List by Collection | Collection ID from **Browse → Collections** |
| Recently changed objects | List by Time | Time field **Last updated**, From `2027-01-01` |

**More than 100 objects:** one run returns one page. To get the next one, enable **Raw
result**. The output is then a single item with `results`, `hasMore` and `nextCursor`. While
`hasMore` is true, pass `{{ $json.nextCursor }}` to **Cursor** in the next request.

## Find information

[find-information.json](find-information.json) ·
Start → Edit Fields (`question`) → Capacities (`search`) → Capacities (`read`) → Edit Fields (`result`)

This flow searches for a topic and reads the content of the best matches.

| Node | Resource → Operation | Settings |
|---|---|---|
| `search` | Objects → Search | Search query `{{ $json.query }}`, Result limit `5` |
| `read` | Objects → Get as Markdown | Object ID `{{ $json.id }}` |

`read` runs once per match. The last node combines the title from the search with the text:

| Field | Value |
|---|---|
| `title` | `{{ $('search').item.title }}` |
| `markdown` | `{{ $json.markdown }}` |

Connect an AI step to answer a question from these items, or an email step to send them.

Capacities matches titles. If AI embeddings are available for your account, it also finds
objects with a similar meaning. It doesn't search the full text word for word. Reads are
limited to 30 per minute, so keep the result limit low.

## Search

[search.json](search.json) ·
Start → Edit Fields (`search-for`) → Capacities (`search`)

| Setting | Value |
|---|---|
| Resource → Operation | Objects → Search |
| Search query | `{{ $json.query }}` |
| Structure IDs | `["RootPage","RootTask"]` |
| Result limit | `20` |

Each match is one item, with the best match first:

```json
{"id": "<object UUID>", "title": "Project Alpha", "structureId": "RootPage"}
```

Clear **Structure IDs** to search all object types. If nothing matches, the node returns
no items and the following nodes don't run. To handle that case, enable **Raw result** and
check whether `results` is empty.

**Search or Browse?** Use **Search** to get every match for a topic. Use **Browse by Name
or ID** when you need exactly one object, because it can stop when the name is ambiguous.
