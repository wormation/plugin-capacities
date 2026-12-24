# Limits and retries

## Rate limits

Capacities limits requests per minute:

| Requests | Per minute |
|---|---|
| Get Space, Get Structures, Save Web Link | 10 |
| All others | 30 |

Each editor lookup, search refresh and next page uses one request on the same account.
Object types, collections and properties share the Get Structures limit. Tags use
List by Structure. Wait before retrying a rate-limited lookup, or enter the ID directly.
Opening a node and saving or running the flow make no picker requests.

The node makes one request per input item. A write adds one request per run if you enter a
**Space ID** (Get Space) or use property names or plain values (Get Structures). Browse uses the limit of
the request behind it: Get Structures for object types, collections and properties.

An HTTP 429 error tells you how many seconds to wait before you run the flow again. For large batches, split the
items and add a **Wait** node.

## Sizes

| What | Limit |
|---|---|
| Input items per run of the node | 1,024 |
| Markdown | 200,000 bytes (UTF-8) |
| Request JSON | 2 MiB |
| API response | 512 KiB |
| Combined output | 100,000 items or 16 MiB |
| Request time | 30 seconds |

Your Wormation server can set lower limits. If a response is too large, reduce the page
size or the number of items.

## Error messages

| Status | Meaning |
|---|---|
| 400, 413 | Capacities rejected the input. The message says why. |
| 401 | The token is invalid or was revoked. |
| 403 | The token lacks a permission, which the message names, or your account reached its quota for objects created through the API. |
| 404 | The ID doesn't exist in the token's space. |
| 429 | Too many requests. Wait the stated number of seconds. |
| 503 | Capacities is unavailable, or an earlier request with the same key is still running. |

## Errors in a batch

By default, a failed item stops the run. Items before it may already have been written.
To process the remaining items, open the node's **Settings** tab and choose **Continue on
the main output** or **Send failures to the error output**.

## Repeat a write safely

The node never repeats a write on its own. If a reply was lost, the write may still have
succeeded.

For creating objects, saving links and appending content, set an **Idempotency key** that
is unique per write and stays the same when you repeat it, such as `{{ $json.key }}`.
Capacities remembers a key for 24 hours and returns the first result instead of writing
again. A key can have up to 255 visible ASCII characters.

- **HTTP 503 with a key:** the first request may still be running. Wait, then try again.
- **No key:** check your space before you repeat the write.
- **Updates and deletions** have no key. Check the object first.
