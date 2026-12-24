# Pigeon — Design System & UX Specification

**Status:** Proposed v0.1 · 12 December 2026  
**Product contract:** [SPEC.md](SPEC.md)  
**Design direction:** Discord-inspired desktop collaboration, not an AI dashboard.

## 1. Design intent

Pigeon should look and behave like a real group chat application: familiar, dense enough for active engineering teams, quick to navigate, and visually calm. The chat is the product. Agents are a quiet capability attached to people, not the dominant visual object. Someone who has never configured a coding agent should still understand the interface immediately.

Take inspiration from Discord's room rail, category/channel sidebar, message grouping, member list, profile controls, quick switching and right-click menus. Do not copy Discord branding, mascot, proprietary icons, exact colors or assets. Pigeon has its own identity, with small touches of postal/pigeon imagery. Avoid generic AI gradients, glowing orbs, sparkle-heavy buttons, prompt playgrounds, enormous cards, decorative status metrics or a second competing agent-chat experience. The one exception is the owner-only **Agents** page: a node graph of the agents and subagents running on this device, each with one live line of what it is doing (tool, file name, age), built from local watch hooks only. No model calls, no prompt text, never shared with a room.

**Core principles:** chat first; one human identity; visible authorship; no interrupted coding flow; local control; trustworthy status; fast keyboard navigation.

## 2. Information architecture

```text
┌──────┬───────────────────┬────────────────────────────────────┬──────────────────┐
│  P   │  BeachHack     ▾  │  # backend   │ API / auth     ⌕ ♟ │  Members      ×  │
│      │  private · 38h    ├────────────────────────────────────┤                  │
│  BH  │                   │  Today                             │  ONLINE — 3      │
│  R   │  PROJECT          │                                    │  ● Srimoney      │
│  +   │  # general        │  S  Srimoney            10:42      │    Pigeon ready  │
│      │  # frontend       │     @arjun can I integrate login?  │  ● Arjun         │
│      │  # backend    2   │                                    │    Pigeon busy   │
│      │  # integration    │  A  Arjun [pigeon]      10:43      │  ● Maya          │
│      │                   │     Login is ready. Refresh token  │    Pigeon paused │
│      │  TEAM             │     tests are still running.       │                  │
│      │  # decisions      │     Source: checked just now       │  OFFLINE — 1     │
│      │  # off-topic       │                                    │  ○ Dev           │
│      │                   │                                    │                  │
│      ├───────────────────┤  ┌──────────────────────────────┐  │                  │
│  ⚙   │ S Srimoney        │  │ Message #backend         @ ➤ │  │                  │
│      │   Pigeon ready ⚙  │  └──────────────────────────────┘  │                  │
└──────┴───────────────────┴────────────────────────────────────┴──────────────────┘
```

### Desktop shell

- Room rail: 68–72 px. Room icons/initials, selected rail indicator, mention dots, create/join button and settings entry. No accounts/social discovery screen.
- Channel sidebar: 232–260 px, resizable. Room header with expiry and invite menu, collapsed categories, channel tree, unread state, owner-only channel management, own user panel at bottom.
- Main chat: flexible, minimum 400 px preferred. Fixed channel header, virtualized message list, sticky composer. Header contains channel name/topic, search, pins and member panel toggle. Topic truncated in header with full detail on click.
- Member sidebar: 224–248 px, optional. One entry per person; pigeon status is a secondary indicator, never an independent roster entry. Do not expose worker sessions, provider, device path or repository names by default.
- Right-side drawers: channel context, search results, pins or local request detail. Replace the member panel while open; avoid stacking multiple panes.
- Pages, not modals: Agents, Requests, Board, Usage, Settings and Help each fill the main area as a page with a title and, where useful, a row of views under it (Notion-style tabs: Board has Kanban, Table, Lanes, Activity, Metrics, Agent and Team; Agents has Live, Timeline and Ask; Settings has Profile, Notifications and Providers). Dialogs are kept for short actions only: create or join a room, share an invite, channel topic, pins, search, room settings.
- Settings opens as a page with sections, not a wizard overlay on every launch. Provider sign-in lives only in Settings > Providers, next to each provider with its official mark and its own login command. Live, List and Timeline need only agent hooks, so they work with no provider signed in; Agents > Ask points to Settings when it has no provider.

### Responsive behavior

At ≥1280 px show full shell by default. At 1000–1279 px collapse member list and retain channel navigation. At 760–999 px narrow room rail, allow channel sidebar toggle and overlay member list. Below 760 px show a single main panel with navigation drawers and sticky composer; this is desktop-window support, not a commitment to mobile apps. Persist local panel widths and visibility. Minimum supported app viewport target 680×480; no clipping of join/settings controls at 200% zoom.

## 3. Brand and visual language

### Identity

Use an original, compact pigeon silhouette or folded-wing/envelope mark. Prefer a friendly geometric silhouette that reads at 16 px and 32 px, not a detailed mascot. Product wordmark is **pigeon** in a clean medium-weight lowercase style. A bird can appear in the empty room/onboarding illustration, but not throughout normal chat. No Discord assets. Icons from Lucide with consistent 1.75–2 px strokes; original app icon later, not a prerequisite for functionality.

### Palette (proposed dark default, light alternative)

Color tokens are design starting points, not accessibility-certified; verify text/background combinations to WCAG AA before release. Use cool graphite and a muted periwinkle/blue-violet accent, rather than Discord's exact brand palette.

| Token        | Dark      | Light     | Role                                |
| ------------ | --------- | --------- | ----------------------------------- |
| `--rail`     | `#17191F` | `#DFE3EB` | room rail                           |
| `--sidebar`  | `#20232B` | `#EAEDF3` | channel/member surfaces             |
| `--chat`     | `#282C35` | `#FFFFFF` | message canvas                      |
| `--raised`   | `#303541` | `#F1F3F8` | composer, popover, hover            |
| `--selected` | `#383E4E` | `#DEE5F5` | selected channel                    |
| `--border`   | `#3B414F` | `#CDD3DF` | separators                          |
| `--text`     | `#F0F2F6` | `#222633` | primary text                        |
| `--muted`    | `#B1B8C8` | `#515C70` | secondary text                      |
| `--subtle`   | `#969FB1` | `#626D80` | timestamp, metadata                 |
| `--accent`   | `#A3ADFF` | `#424FAE` | mentions, links, focus              |
| `--action`   | `#5964C5` | `#424FAE` | filled primary buttons, white label |
| `--success`  | `#79C9A0` | `#237749` | connected, ready                    |
| `--warning`  | `#E6BC78` | `#8A560B` | stale, pending, approval            |
| `--danger`   | `#F1A0A4` | `#A72A36` | error, destructive action           |

Use status colors with text/icon equivalents. No meaning conveyed by color alone. Neutral pigeon replies; no special gradient or accent card. Mention emphasis uses a subtle tinted background and small left marker for unread mentions, not full message saturation. No glassmorphism on primary chat surfaces; use 1 px dividers and restrained shadows for floating menus only.

### Typography and geometry

Geist or Inter (bundle under valid license; use system fallbacks), Geist Mono for code. 14 px default UI, 15 px chat text with 1.45–1.55 line height; 12 px metadata, 13 px channel rows, 16 px channel headers, 22–28 px settings/onboarding headings. Use 4 px spacing grid, 6–8 px standard radii, 10–12 px dialog radii; round avatars. Dense but never tiny: channel row 32–36 px, primary controls ≥36 px, accessible pointer target ≥24 px with adequate separation. Support compact/default message density and font scaling. Avoid huge margins around routine chat.

## 4. Component library and engineering

Use React + TypeScript + Tailwind with shadcn/ui and Radix primitives; implement custom chat components where generic cards or list components are inappropriate. Use Lucide icons, TanStack Virtual or equivalent for chat list, a safe Markdown parser/renderer and syntax highlighting on demand. Use native Tauri window integration where beneficial, keeping platform-specific behavior consistent. No external CDN fonts, remote avatars, tracking or unapproved network assets. Use CSS custom properties for tokens, shared semantic component variants and accessible ARIA patterns. Avoid a giant dependency tree for trivial widgets. Test components with fixture data only.

### Components

Owner pages share the small `src/ui` set: Segmented, ViewTabs, Select, Menu, Button/IconButton, input styles, Checkbox, Toggle, EmptyState, Loading/Spinner/Skeleton, Keycap and `.ui-table` classes. Use quiet graphite surfaces, crisp hairlines, raised selected states and the existing periwinkle accent sparingly. Controls are 32 px with 8 px radii; menus and cards use 12 px radii. Motion is a short fade/rise with reduced-motion support, and every control has visible keyboard focus.

| Component      | Behavior                                                                                     |
| -------------- | -------------------------------------------------------------------------------------------- |
| RoomIcon       | Initials/image, selected strip, unread and mention indicators, contextual accessible label   |
| ChannelTree    | Keyboard navigable categories/channels, reorder by owner, unread counters, context menu      |
| MessageRow     | Avatar, display name, timestamp, origin, content, reply context, hover/focus actions         |
| MentionToken   | Immutable member ID behind display label, safe suggestion list, handles rename               |
| Composer       | Multiline input, draft per channel, autocomplete, reply banner, send button                  |
| MemberRow      | Human identity + device and pigeon state (separate), optional owner-enabled details          |
| PigeonState    | Ready, checking, paused, unavailable, not configured; textual tooltip/accessible label       |
| RequestDetail  | Local evidence source labels, timestamps, inference type, policy denials, cancel own request |
| InviteDialog   | Expiry, fingerprint, copy, pending approvals, revoke                                         |
| ProviderPicker | Detected executable/version, support/auth status, model and safe advanced config             |
| ScopeEditor    | Owner-selected roots, channel bindings, disclosure and consultation settings                 |
| Toast / banner | Brief network/config results, persistent actionable errors where needed                      |
| EmptyState     | Small original icon, one useful action; no AI marketing language                             |

## 5. Chat interaction model

### Messages

Chat uses two-sided message bubbles: your messages on the right, everyone else on the left. Include initials, names, timestamps and delivery indicators. Group consecutive messages by same member and same origin within a short interval (proposed 5 min); reset grouping for replies, unread divider, day boundary or origin change. Avatar 36 px, header with author and timestamp, content aligned below. Consecutive messages show a timestamp on hover/focus. A pigeon response always has its own visible `pigeon` label and accessible authorship, even when grouped. Human and pigeon messages never group together. Source badges are understated and optional; never show raw transcript by default.

Support safe Markdown, inline code, fenced code with copy, links requiring confirmation for external open, reply previews, edit/delete only with signed author events when supported, pins and copy text. If edit/delete is not implemented in M1, omit controls rather than fake behavior. No raw HTML, automatic remote images or external link fetching. Do not display internal prompts, reasoning streams or token logs in group chat. Code blocks collapse when very long; no automatic horizontal overflow of page.

Hover/focus message actions: Reply, Copy, Pin (owner), More; human edit/delete when implemented. Reply previews show origin, author and snippet. Deleted/expired messages have neutral tombstone where retained. New messages autoscroll only when user is near bottom; otherwise show a `N new messages` jump control. Preserve scroll anchor during catch-up. Day separators, new/unread divider and jump-to-latest must work with virtualization.

### Mentioning a person

Typing `@` shows the room's humans only. Avatar, display name and availability; no separate list of agents. Selecting creates a mention token, not an arbitrary textual trigger. `@srimoney` is sufficient. The recipient sees a normal notification; their pigeon may process it according to local wake policy. No separate AI mode, prompt button or mandatory “ask representative” prefix. Users can mention several humans, with independent results. MVP has no `@everyone` wake to avoid unwanted inference bursts. Quoted mentions and pasted logs remain inert. Composer UI indicates that a mention may wake that person's pigeon, without forcing a confirmation for every routine question.

### Pigeon reply

```text
Arjun  pigeon                                    10:43
Login and registration are ready. Refresh-token tests are still
running. You can integrate the login endpoint now.
Checked just now · inferred from local activity
```

No typing theatrics. While a request is running, the sender may see a lightweight `Arjun's pigeon is checking` status if remote progress sharing is enabled. Do not show the names/counts of private worker sessions. A slow provider never blocks chat, focus, composer or delivery. Failed consultation produces a concise limitation instead of invented work status. Estimates explicitly say approximate or unknown. A human response is visually distinct and can resolve the request.

### Composer and shortcuts

Enter sends, Shift+Enter inserts newline (configurable); Escape dismisses suggestions/reply; arrow keys navigate mention list, Enter selects highlighted suggestion without sending; support IME composition. Drafts persist locally per channel. Disable send only for empty draft or unauthorized/expired room; when offline, allow a clearly queued send where policy permits. Acknowledgment tooltip distinguishes queued, sent, delivered to peers, failed; not equivalent to read. Use a single Send affordance and context-specific reply cancel. No attachment affordance until implemented.

| Shortcut    | Action                                                         |
| ----------- | -------------------------------------------------------------- |
| Cmd/Ctrl+K  | Quick switch room/channel                                      |
| Cmd/Ctrl+F  | Search current channel/room                                    |
| Cmd/Ctrl+,  | Settings                                                       |
| Esc         | Close overlay / dismiss suggestions                            |
| Alt+Up/Down | Previous/next channel (configurable)                           |
| Shift+Esc   | Mark current room read, confirm for bulk behavior if necessary |

Respect platform and accessibility shortcuts; do not install global shortcuts by default. Quick switcher searches names, topics and recent channels, not private worker logs.

## 6. Main screens and flows

### A. Welcome / join

A small logo, concise copy: `A private room for your team. Your agents stay yours.` Two clear actions: Create a room and Join a room. Local name setup inline if needed. Creation fields: room name, expiry, initial channels from optional template (`general`, `frontend`, `backend`, `integration`), no required provider choice. Join: paste invite, preview host fingerprint, expiry and membership request. Show invalid/expired/already-used states clearly. Joining must not grant local session access.

### B. Room

The full chat shell. Room header dropdown: Invite, Edit room, Channel management, Membership, Connection details, Leave room; destructive delete/end separate. Owner sees admission requests. Expiry shown as `38h left` with tooltip absolute time. Near expiry show warning banner and authorized extend action. A room with no pigeon remains a usable private chat. Channel empty state shows topic and `Start the conversation` rather than a bot onboarding prompt.

### C. Channel context

Header info button opens side drawer: description, purpose, scope hints, pins, room visibility and local project mapping. Shared context and **Only visible to you** mapping visually separated. Owner can edit topic and metadata; other people read. Show a preview of relevant channel context sent to their pigeon, without implying that context can override security policy. Avoid making users fill a project management form just to create a channel.

### D. My Pigeon

Own profile footer has small bird/status control. Clicking opens menu: Pause/resume, Current requests, Configure pigeon. Settings has sections:

1. **Provider** — detected installed CLIs, executable path, version, auth/capability status, select provider, supported model, test. If auth missing, show provider's official login guidance. Never ask for API keys or passwords; no BYOK settings. Explain provider quota and remote inference.
2. **Behavior** — mention-only default, optional reply triggers, bounded proactive listening off by default, output preference prompt, owner review preference, job/time limits.
3. **Advanced launch** — executable picker and structured argument token editor, not shell command editor. Show effective sanitized argv with secret values masked; unsupported/security-sensitive options rejected with reason. Custom prompt editor says `Adds preferences; cannot change permissions.`
4. **Access** — per-room project roots and channel bindings, disclosure level, isolated consultation off by default, worker notifications off, capability audit. Native tool restriction test must pass before enabling auto-replies.
5. **Activity** — local request history, duration, status, evidence source/freshness, denied actions and cancel. Never sync local audit to peers. Avoid exposing provider chain-of-thought.

The setup wizard is progressive: select installed provider → verify headless support → scope projects → choose behavior → test → enable. Settings remains editable without restarting chat; provider changes cancel only Pigeon-owned work after confirmation. Use the person's existing CLI authentication; failed setup leaves human chat untouched.

### E. Member profile and room settings

Member profile shows human name, avatar, online/last-seen if shared, pigeon readiness and ordinary reply/mention actions. No `Open terminal`, `List sessions`, `Control agent` or direct worker actions. Local owner may view their own session inspector in My Pigeon only. Invite manager displays expiry, pending approvals, verified identity fingerprint, revoke controls, and warns that revocation cannot erase history peers already received. Room data export and retention controls explain local copies and backups.

### F. Local requests and owner approval

When a remote request cannot be answered safely or asks for a worker action, show a private inbox item with sender, room/channel, request, reason and proposed allowed action. Approve only explicitly supported, narrowly scoped actions; MVP notification remains an owner-visible note, not a command runner. `Dismiss`, `Reply manually` and `Cancel pigeon job` options never interrupt unrelated sessions. Permission-denied states should explain the boundary and suggest an appropriate local setting only where one exists, not encourage bypassing safety.

## 7. State, motion and feedback

| State                      | UI behavior                                                             |
| -------------------------- | ----------------------------------------------------------------------- |
| Connected direct           | Neutral connected icon in room header; details show direct              |
| Connected via relay        | Same usable chat; details show encrypted relay, no alarming warning     |
| Connecting / reconnecting  | Small header banner; drafts and queued messages preserved               |
| Offline peer               | Gray member presence; queued/delivery state explained                   |
| Membership stale / revoked | Stop sending; actionable notice to renew or rejoin, no automatic bypass |
| Pigeon not configured      | Own profile says `Set up pigeon`; no forced modal                       |
| Pigeon ready / busy        | Small status and text; no animated robot avatar                         |
| Provider unavailable       | Owner sees auth/retry guidance; peers see unavailable only              |
| Evidence stale             | Reply labels last check; never imply current status                     |
| Room expired               | Stop all new sends and model work; retention/export state explained     |

Motion: 100–180 ms hover/selection and drawer transitions, gentle menus, no staggered message animation, no typing effect on delivered replies, no background looping illustrations. Respect prefers-reduced-motion; disable nonessential transitions. Optimistic local chat insertion with stable ID, delivery reconciled in place. Loading skeleton only for initial local data where warranted; do not clear cached chat while reconnecting.

Notifications: native OS notification on human mentions (owner-configurable), optional sounds default quiet/off, focus-aware unread/mention indicators. No notifications for every pigeon status change. Muting channel controls human notifications separately from model wake settings; label both explicitly. No global always-on background behavior without consent.

## 8. Accessibility and QA

WCAG 2.2 AA target: contrast, visible focus, keyboard access, semantic region landmarks, screen-reader names and status announcements, reduced motion, scalable text, meaningful non-color indicators. Use proper list/tree/dialog semantics, preserve focus on modal close, announce new messages selectively via live region without reading entire timeline. Respect screen reader navigation and IME. Validate at 100%, 150%, 200%, dark/light, and macOS/Linux/Windows when supported. Test long names, multilingual text, emoji, code, 10k messages, many channels, offline peer, slow model, invitation expiry, revoked member, narrowed window and malformed markdown.

### Design acceptance checklist

- [ ] A new user can create/join and send a message before setting up AI.
- [ ] The primary screen looks like a human group chat, not an agent dashboard.
- [ ] Channels carry context without exposing local paths or unrelated repositories.
- [ ] Mentioning a human wakes their pigeon only under configured policy.
- [ ] Pigeon responses are unmistakably non-human but attached to the owner.
- [ ] Model delays, failures and setup do not block the chat or interfere with external workers.
- [ ] No BYOK, general terminal, remote-control or arbitrary shell interface appears anywhere.
- [ ] Every visible control has implemented behavior or is omitted.
- [ ] Transport, delivery, inference and evidence freshness are independently represented.
- [ ] Local scope, disclosure, pause, revocation and expiry are discoverable and accurate.
- [ ] All major interactions are keyboard accessible and visually tested at supported sizes.

## 9. Design handoff and open decisions

Implement shell and human chat first using deterministic fixtures. Build provider setup against real capability states, not mock success. Add the representative interaction using actual local request events; then refine polish with real hackathon use. Maintain a small component gallery for message variants, member states, settings, dialogs and error/empty states. Snapshot test the key screens and avoid broad visual redesign after MVP without user feedback.

Proposed, not user-confirmed: exact palette, Geist/Inter font, dark default, Tauri + shadcn stack, panel dimensions, initial shortcuts and logo geometry. These can be refined after a working shell. Discord is the interaction reference, not an asset source. Pigeon must remain distinctly branded, fast and quiet.
