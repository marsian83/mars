# qml/tripwire

The sheet that asks about groups the account gained. Core's side is the `tripwire` module
(`core/daemon/src/modules/tripwire/CONTEXT.md`): the sheet shows every `group.added` row of
`prompts` together and answers each with `prompt.answer {id, choice}`.

- It is the password sheet's surface and look (Sheet, Glass, the `auth*` tokens, the admin
  badge), on a frost over every output (`Sheet.systemModal`, as the password sheet): a question about
  the account, not a panel.
- Main.qml opens the slot when a `group.added` row appears; the sheet closes itself once none is
  left. Rows answered elsewhere (another core, a script) just go.
- No way out but answering while the system can take an answer: no press outside closes it,
  Escape is swallowed and Enter is bound to nothing. Undo and Confirm sit side by side with the
  same weight, neither default; only Undo takes Tab focus, so Tab, Tab, Enter can never confirm.
  Once every row is answered they give way to Done, which puts the rows away (`prompt.cancel` on
  each).
- A failed answer (a row in `failed`: no root side, no answer, a refusal) shows core's `error`
  under the row, keeps Undo and Confirm to try again, and adds Later: `prompt.cancel` on each
  `failed` row, which core sets aside (core's CONTEXT.md, the same per-row rule); a row still
  `asking` stays to be answered. A failed `prompt.answer` call with no `failed` row (core gone,
  a timeout) also offers Later, and a refused `prompt.cancel` closes the sheet anyway, so
  nothing on core's side can trap the person behind it.
- Each row: core's `title`, `meaning` (red when `grave`) and when it happened; after an answer
  only core's `note`.
- `send tripwire preview` shows two made-up rows (one failed, so Later shows; one removed) with
  no core behind them; their buttons do nothing and Later closes it. The rows copy core's words:
  the preview is the ui's alone (front.rs sends it straight to the ui), and a core-made preview
  would need preview rows in the live core's prompt list.
