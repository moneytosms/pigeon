# Review one local snapshot

The desktop demo and terminal offer a **private exercise** in owner approval.
They do not read your chat, repository, provider sessions or running workers.
Enter check counts yourself or choose the fixed example. A local rule
evaluates only the counts displayed on the review card. It
does not use a model, consume provider quota, or send a reply to a room.

## Desktop

1. In the sample workspace, open **Settings** (Ctrl or Command + comma).
2. Under **My pigeon**, open **Try a private review**. Choose **Enter counts**
   or **Use example**. Review the source, observation time and totals before
   deciding. Each count is a nonnegative integer. Their sum cannot exceed 10,000.
3. Choose **Decline**, or **Approve once** to evaluate only those counts.
   Use **Cancel review** while it runs. Closing the exercise or Settings
   discards the review. Results expire after 60 seconds from request creation.
   **New review** always starts without a grant.

Typing a mention cannot start this flow. There is no approval inbox on a
public relay, no action on a peer's device, and no command field.

## Terminal

From the source checkout with Node.js 24:

```sh
node scripts/consult-preview.mjs
```

To use your own values instead, run `node scripts/consult-preview.mjs --counts 8 1 1`
with the passed, failed and pending totals in that order. Use an interactive
terminal, not a pipe. Review the counts and type `approve`, `decline` or `cancel`. A live
consultation is blocked: `node scripts/consult-preview.mjs --live` reports
that it is unavailable and exits with status 2.

## What this does not prove

A provider reporting an existing login is not a permission grant. This
exercise cannot inspect a worker or change its active history. No linked
provider is advertised as safe to run. M3 and M4 still require verified
confinement, a real scoped source with freshness checks, a worker that
continues unchanged, and a separately authorized reply path.
