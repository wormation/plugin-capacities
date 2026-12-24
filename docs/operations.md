# Operations

Choose a **Resource** first. **Operation** then shows only what fits that resource. The
names in the second column are the stored values for MCP and imported flows.

For [lookups](getting-started.md#find-ids), the optional `lookupStructure` setting
limits collection and property choices in the editor. It has no effect on the request
sent by the running node. Use `structureId` or `updateStructure` for execution.

## Output rules

- A list becomes **one item per result**. This covers Search, the five lists, Get
  Structures and Browse. An empty list produces no items, so the next node doesn't run.
- Every other operation returns one item per input.
- **Raw result** (`keepPage`) keeps a list in one item, including empty lists. Paged lists
  add `hasMore` and `nextCursor`. The entries are in `results`, or in `structures` for Get
  Structures. Browse prepares its own list, `options`, from the API response.

- **Simple output** (`simple`) turns the typed properties of a returned object into plain
  values, such as `"status": "Done"`, and adds `title`. It is available for Get, Create
  with Properties, Update and Restore from Trash. Tasks always use it.
- Write receipts contain `spaceId` only if you entered a **Space ID**.

## Space (`space`)

| Operation | Stored value | Settings | Output |
|---|---|---|---|
| Get Space | `getSpace` | – | The space with `id` and `title` |
| Get Structures | `getStructures` | – | One item per object type, with properties and collections |
| Browse by Name or ID | `browse` | Browse, Find by name, Object type ID, Select one result | One item per match with `id` and `title` |

See [Find IDs](getting-started.md#find-ids) for Browse. Without a name, Browse
returns objects and tags in pages of 100. With a name it returns up to 50 matches.

## Objects (`objects`)

| Operation | Stored value | Settings | Output |
|---|---|---|---|
| Search | `searchObjects` | Search query, Structure IDs, Result limit 1–50 | One item per match |
| Get | `getObject` | Object ID | Object with properties and blocks |
| Get as Markdown | `getMarkdown` | Object ID | `id`, `structureId`, `markdown` |
| List by Structure | `listByStructure` | Structure ID | One item per object |
| List by Tag | `listByTag` | Tag ID | One item per object |
| List by Collection | `listByCollection` | Collection ID | One item per object |
| List by Time | `listByTime` | Time field, From, To, Structure IDs | One item per object |
| List Backlinks | `listBacklinks` | Object ID | One item per linking object |
| Create from Markdown | `createObject` | Structure ID, Markdown | `id` |
| Create with Properties | `createStructuredObject` | Structure ID, Properties, Collections, Block properties | The created object |
| Update | `updateObject` | Object ID, Structure ID, Properties, Collections, Block properties | The updated object |
| Update Properties from Markdown | `updateFromMarkdown` | Object ID, Markdown | The updated object |
| Delete | `deleteObject` | Object ID, confirmation | `id`, `status` |
| Restore from Trash | `restoreObject` | Object ID | The restored object |

- **Lists** return 1–100 objects per request (**Page size**). **Cursor** selects the next
  page.
- **List by Time** needs **From**, **To** or both. Enter a day such as `2027-01-31`, which
  counts in full and in UTC, or a time such as `2027-01-31T09:00:00+01:00`.
- **Structure IDs** is a JSON array of 1–25 IDs, such as `["RootPage","RootTask"]`.
- **Update** only changes what you enter. `[]` in **Collections** resets the object to its
  default collection.
- **Update Properties from Markdown** reads YAML such as `tags: Work, Research`, with or
  without `---` lines, and ignores any text below it. Keys are `description`, `tags`,
  `aliases` and property names in camelCase (`Due date` → `dueDate`). A key replaces the
  whole value. Write linked objects as `[[Title]]`. On whiteboards, Capacities only updates title and tags.
- **Delete** moves the object to the trash and needs a confirmation. Permanent deletion
  needs a second one. `status` is `trashed` or `deleted`.

## Tasks (`tasks`)

| Operation | Stored value | Settings | Output |
|---|---|---|---|
| Create Task | `createTask` | Title, Status, Date, Properties | The created task |
| Update Task | `updateTask` | Object ID, Title, Status, Date, Properties | The updated task |

- **Status** is the name or ID of a status in your space, such as `Done`.
- **Date** is a day (`2027-01-15`) or a time with `Z` or an offset.
- Empty fields stay unchanged. To clear one, set it to `null` in **Properties**, such as
  `{"date": null}`.
- Use **Properties** for everything else, such as your own task properties by name.
- **Reminders:** set `{"date": {"start": "2027-01-15T09:00:00Z", "reminder": {"offset": "-PT15M"}}}`
  in **Properties** instead of **Date**. Reminders need a Capacities subscription.
- **Repeating tasks:** a done status completes the current occurrence and moves the task to
  the next one. Running it twice completes two. To complete one occurrence safely, send its
  date in **Properties** instead of **Status**:
  `{"status": {"type": "label", "label": [{"id": "done"}], "scheduledDate": "2027-01-15"}}`.
- To add notes, continue with **Blocks → Append to Object** and `{{ $json.id }}`.

## Properties

**Properties** is a JSON object. Use names and plain values, or the typed values of the API.
You can mix both.

### Names and plain values

```json
{"Status": "Done", "Due date": "2027-01-15", "Topics": ["Work", "Home"], "Pages": 320}
```

| Property type | Plain value |
|---|---|
| Title, text, URL, rich text | Text |
| Number | `42` |
| Checkbox | `true` or `false` |
| Date | `"2027-01-15"`, `"2027-01-15T09:00:00Z"` or `{"start": "…", "end": "…"}` |
| Label | Option name or ID, or a list of them |
| Linked objects, tags | Object ID or copied reference, or a list of them |
| Aliases | List of texts |
| Icon | An emoji |

- Names ignore upper and lower case. If two properties share a name, use the ID.
- `null` clears a value. The title can't be empty.
- An unknown property or option fails before anything is written. The error lists the
  available names.
- The node reads the property definitions once per run. This has two consequences:
  - Leave **Space ID** empty. Both need the one extra request that a run may make.
  - **Update** needs the object's type in **Structure ID**, such as `RootPage`.

### Typed values

Typed values are sent without a lookup. Keys are property IDs, which you can find with
**Browse → Properties**.

| Type | Value |
|---|---|
| Title | `{"title": {"type": "title", "title": {"value": "New title"}}}` |
| Text | `{"description": {"type": "text", "text": {"value": "Summary"}}}` |
| Number | `{"<property ID>": {"type": "number", "number": {"value": 42}}}` |
| Checkbox | `{"<property ID>": {"type": "boolean", "boolean": {"value": true}}}` |
| Date | `{"date": {"type": "date", "date": {"dateResolution": "day", "start": "2027-01-15"}}}` |
| Label | `{"status": {"type": "label", "label": [{"id": "done"}]}}` |
| Linked objects | `{"tags": {"type": "entity", "entity": [{"id": "<object UUID>"}]}}` |

Lists of labels and linked objects replace the current ones.

## Blocks (`blocks`)

| Operation | Stored value | Settings | Output |
|---|---|---|---|
| Append to Object | `appendBlocks` | Object ID, Markdown or Blocks, Position | The updated object |
| Replace | `updateBlock` | Object ID, Block ID, one block | The updated object |
| Delete with Children | `deleteBlock` | Object ID, Block ID, confirmation | The updated object |

- Set **Content format** to **Blocks** to send an array such as
  `[{"type":"HorizontalLineBlock"}]`. Leave out `id` on new blocks.
- **Position** is End, Start or After a block. After a block needs the ID of that block.
- A whiteboard gets one new card. It doesn't support parent, property or After a block.
- **Replace** can't change the type of a block. Leave out nested `blocks` to keep them.
- **Delete with Children** also removes nested blocks.

## Daily notes (`dailyNotes`)

| Operation | Stored value | Settings | Output |
|---|---|---|---|
| Append to Daily Note | `appendDailyNote` | Markdown or Blocks, Date, Omit timestamp heading | `status: accepted` |

Without a date, Capacities uses today in UTC. If **Markdown** isn't set, the node uses the
`markdown` field of the input item.

## Web links (`webLinks`)

| Operation | Stored value | Settings | Output |
|---|---|---|---|
| Save Web Link | `saveWebLink` | Web link URL, Title, Description, notes | `id` |

The URL must start with `http://` or `https://`, contain no credentials and be at most
8 KiB long. In Blocks mode, notes are keyed by property ID, such as
`{"media_notes":[{"type":"HorizontalLineBlock"}]}`.

## Before you write or delete

- With a **Space ID**, a mismatch stops the whole batch before any change. See
  [Check the space](getting-started.md#optional-check-the-space-before-writing).
- The confirmations apply to **every input item**. Check the IDs and the number of items
  first. Changing the operation in the editor clears the confirmations.
- For read-only flows, use a token without `api:write`. The node shows all operations and
  Capacities enforces the token's permissions.

## Not supported

- **Media uploads.** They need raw binary parts that the plugin interface can't send.
- **Reading all pages of a list at once.** A run may make one request per item. See
  [More than 100 objects](workflows/README.md#list-objects) for a loop.

All 20 other supported routes of the Capacities API 1.0.0 are covered.
