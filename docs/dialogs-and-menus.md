# Dialogs and menus

One dialog shell and one menu, in the look of Chart settings. What there is, and what is on them.

## The shared parts

- `components/Dialog.tsx`: the shell. Header (title, search, cross), body that scrolls, footer; Escape, the backdrop, Tab
  kept inside, focus given back to a keyboard. `SearchHead` is the search across a picker's header.
- `components/SettingsShell.tsx`: tabs down the side (a strip along the top on a phone), "Find a setting", its results.
- `components/Menu.tsx`: a menu at a point: `Menu`, `MenuGroup`, `MenuItem` (icon, tone, note, tag, keys, tick, unfolding).
- `lib/leave.ts`: how one goes away: the page has its keys back at once, the picture fades after.
- Looks: `.dialog`, `.menu`, `.set` in `styles.css`; `components/settings-look.css` for rows, cards and switches.

Checked by `scripts/modal-flows.mjs`.

## Every one there is

Done: on the shared parts and looked over. Look only: has the new corners, spacing and shadow from the shared style, its
own insides as they were. To do: as it was.

| What | Where | State |
| --- | --- | --- |
| Chart settings (the reference) | ChartSettings | Done |
| Settings | Settings | Done |
| Indicators | IndicatorPicker | Done |
| Symbol search, Add to watchlist | SymbolSearch | Done |
| Commands | CommandPalette | Done |
| Chart's right-click menu, its order rows and TPO profile | ChartMenu | Done |
| Price scale's right-click menu | ScaleMenu | Done |
| Drawing's right-click menu | ChartMenu | Done |
| Alert line's right-click menu | ChartMenu | Done |
| TPO settings | TpoSettings | Look only (tabs shared) |
| Frame a picture | FrameWindow | Look only |
| Winner Study export | WinnerExport | Look only |
| Keyboard & mouse | Help | Look only |
| Change timeframe, Go to date | ChartJump | Look only |
| Watchlist import and export | WatchlistIO | Look only |
| Analytics export | AnalyticsExport | Look only |
| New paper order, order confirm | OrderTicket | Look only (shell; no change in what they do) |
| Script editor | FormulaEditor | Look only, own shell |
| Sign in on this server | LocalSignIn | Look only, own shell |
| Trade card | PnlCard | Look only, own shell |
| Announcement | AnnouncementBanner | Look only, own shell |
| Watchlist row, header and empty-space menus; flag colours | WatchlistPanel, FlagMark | Look only |
| Watchlist columns, lists, names, note | WatchlistPanel | Look only |
| Timeframe, chart type, footprint, TPO menus | TimeframeMenu, ChartPanel, TpoMenu | Look only |
| Layouts, charts on screen, more sections, add a panel | LayoutsMenu, LayoutPicker, TopSections, Layout | Look only |
| Alerts, DOM, Tape, Flow, Signals, Trade account, Screener export menus | their panels | Look only |
| Winner Study "On the chart" menu | WinnerStudyPanel | Look only |
| Drawing templates, drawing styles, indicator defaults | DrawingSettings, DrawingToolbar, StudySettings | Look only |
| Drawing rail's flyouts | RailLists | Look only |
| Indicator settings, info box fields, alert line style | StudySettings, InfoBoxSettings, AlertStyleSettings | To do |
| Drawing settings | DrawingSettings | To do |
| Colour picker | ColorPopover | To do |
| My position's boxes | MyPosition | To do |
| Order ticket on the chart, live ticket | ChartTrade, LiveEntry, PositionTicket | To do (shell only) |
| Desktops' menu; phone's desktops | Desktops | To do |
| Heatmap options | Heatmap | To do |
| Broker status | BrokerStatus | To do |
| Object tree | LayersPanel | To do |
| Drawing tools on a phone | DrawingSheet | To do |
| Phone's sections | MobileShell | To do |
| Messenger and its emoji | Messenger | To do |
| Trade journal's details; section drawer | TradeJournalPanel, SectionDrawer | To do |
| Alert forms | RuleAlertForm, ScriptAlertForm, AlertsPanel | To do |
| Markup's bars and pickers | Markup | To do |
| Browser's own confirm boxes ("Reset workspace?") | several | To do: ask first |
