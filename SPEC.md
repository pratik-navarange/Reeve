# Reeve: Expense & Lend Tracker. Final Spec
Tagline: Track it. Lend it. Settle it. (Track = expenses/budget, Lend = money given, Settle = clear the account.)
Name origin: Reeve, medieval estate officer who kept the lord's accounts.

## Product
- Android + iOS. INR only, amounts in paise (INTEGER). Offline-first, no network, no polling.
- Two separate worlds, never mixed: (a) lending to people, (b) personal monthly expenses.
- Tabs: People, Budget + separate round `+`. Quick Add: Lent / Expense.
- Categories fixed: Food, Travel, Bills, Shopping, Savings, Other.
- Pending = returnable GIVEN - RETURNED, min 0. Gift (non-returnable) not counted. Settled = sum of RETURNED.
- Mark Settled = one RETURNED entry (note "Settled") for full pending; idempotent.
- Edit/Delete: Select mode (tick entries, bottom bar Edit/Delete) + Undo snackbar. No swipe.
- Backup: JSON only (Export, Restore). No CSV. No app lock, no rollover.
- Reminders: Daily Reminder (log today's expenses, default 9:00 PM) + Time boxes + Pending Returns (off by default).
- Settings (section cards): Budget > Monthly Limit | Reminders | Backup | Appearance (System/Light/Dark).
- Monthly Limit: editable amount + ruler (Rs 0-1,00,000, 1,000 steps). No chips.

## Tech
- Rust core `budget_core` (rusqlite bundled, WAL, user_version migrations), UniFFI 0.28 bindings.
- iOS: SwiftUI. Android: Kotlin + Jetpack Compose. No Room/Retrofit.
- Dates: unix seconds UTC. Lists paginated (50). Animations only transform/opacity, one spring style.
- Release: opt-level z, lto, codegen-units 1, panic abort. Android: R8 on, arm64-v8a only. Target size 6-15 MB.

## Design (iOS 27 Liquid Glass)
- Light bg #F2F2F7, blue #007AFF, pending #C93400, settled #1F7A33, delete #D70015.
- Dark = pure AMOLED: bg #000, glass ~12% white, blue #0A84FF, orange #FF9F0A, green #30D158, red #FF453A.
- Font system (-apple-system / SF). Compact boxes, amount always centered, solid 8-tooth gear icon top-right.
- Floating capsule tab bar bottom-left + round blue `+` bottom-right.
- Budget: glass card with ring (% used), Remaining (green), "of limit . Month", chip "per day . days left",
  divider, Spent this month, stacked category bar; then Recent.
  Slim vertical glass pill on the left (Daily spending bars | Categories list | To buy cart): each icon toggles its own
  section (Days/Weeks/Months + Daily spending card | Categories card | To Buy This Month), all closed by default.
  Category icons in Categories/Recent rows are drawn in the category colour with no coloured tile behind them.
- English copy iOS style: To Receive, People, Lent, Expense, Gift, Time, Monthly Limit, Daily Reminder,
  Pending Returns, Export Backup, Restore Backup. Footer: Indian Rupee (Rs) . Works offline . Data stays on this phone.
- Icon: Give & Return (two curved arrows + Rs), Light version: white->#D8E5DE gradient, glyph #0F9D6B.

## Play Store
Title: Reeve: Expense & Lend Tracker (29 chars)
