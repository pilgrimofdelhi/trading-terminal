# Dialogs and menus

One dialog shell and one menu, in the look of Chart settings. What there is, and what is on them.

## The shared parts

- `components/Dialog.tsx`: the shell. Header (title, search, cross), body that scrolls, footer; Escape, the backdrop, Tab
  kept inside, focus given back to a keyboard. `SearchHead` is the search across a picker's header.
- `components/SettingsShell.tsx`: tabs down the side (a strip along the top on a phone), "Find a setting", its results.
- `components/Menu.tsx`: a menu at a point: `Menu`, `MenuGroup`, `MenuItem` (icon, tone, note, tag, keys, tick, unfolding;
  `stay` for a list of things to turn on and off).
- `lib/pop-menu.ts`: `ref={popMenu}` on a `.menu` that drops from a button: the arrows, Home and End, kept in the window.
  Its rows are `MenuItem`s, or its own controls.
- `components/FloatPanel.tsx`: the header, and Cancel and Ok, of a settings window beside the chart (`lib/float-window`).
- `lib/ask.ts`: `await ask(question, yes, danger)` before something is deleted or replaced, in place of `confirm()`; and
  `askName` in place of `prompt()`. Cancel has the focus; Escape, the cross and a press outside are no.
- `lib/leave.ts`: how one goes away: the page has its keys back at once, the picture fades after (`[data-leaving]`).
- Looks: `.dialog`, `.menu`, `.set` and the one frame of everything that floats, in `styles.css`;
  `components/settings-look.css` for rows, cards and switches.

Checked by `scripts/modal-flows.mjs` (`--only questions` for every question asked) and `scripts/trade-flows.mjs`; a picture
of each by `scripts/contrast-audit.mjs --pictures`.

## Every one there is

Done: on the shared parts and looked over. Frame: its frame, corners, cross and motion are the shared ones, its insides
its own on purpose.

| What | Where | State |
| --- | --- | --- |
| Chart settings (the reference), Settings, TPO settings | ChartSettings, Settings, TpoSettings | Done |
| Indicators; symbol search and Add to watchlist; commands; keyboard & mouse | IndicatorPicker, SymbolSearch, CommandPalette, Help | Done |
| Questions before something is deleted, forgotten or replaced; a layout's name | Ask | Done |
| Chart's right-click menus: the chart, its orders, a TPO profile, the price scale, a drawing, an alert's line | ChartMenu, ScaleMenu | Done |
| Watchlist's right-click menus, columns and rows, lists, flag names, note; flag colours | WatchlistPanel, FlagMark | Done |
| DOM's right-click menu, columns, clear | DomPanel | Done |
| Alerts' and Signals' menus | AlertsPanel, SignalsPanel | Done |
| TPO, chart type, timeframe and footprint menus | TpoMenu, ChartPanel, TimeframeMenu | Done |
| Layouts, charts on screen, more sections, add a panel, desktops | LayoutsMenu, LayoutPicker, TopSections, Layout, Desktops | Done |
| Tape's exchanges, Flow's notices, the trade account's switch | TapePanel, FlowPanel, TradePanel | Done |
| Winner Study: Show, Export | WinnerStudyPanel, WinnerExport | Done |
| Drawing rail's lists, drawing templates, saved styles, indicator defaults | RailLists, DrawingSettings, DrawingToolbar, StudySettings | Done |
| Indicator, info box, drawing and alert line settings | StudySettings, InfoBoxSettings, DrawingSettings, AlertStyleSettings | Done |
| Colour picker | ColorPopover | Done |
| Object tree; messenger; broker status; heatmap options | LayersPanel, Messenger, BrokerStatus, Heatmap | Done |
| My position's boxes | MyPosition | Done |
| Alert forms | AlertsPanel, RuleAlertForm, ScriptAlertForm | Done |
| Trade journal's details; section drawer | TradeJournalPanel, SectionDrawer | Done |
| Watchlist import and export; analytics export; change timeframe, go to date | WatchlistIO, AnalyticsExport, ChartJump | Done |
| Script editor; position's card; sign in on this server | FormulaEditor, PnlCard, LocalSignIn | Done |
| Frame a picture | FrameWindow | Frame |
| Announcement | AnnouncementBanner | Frame |
| Markup's bar | Markup | Frame |
| A phone's sections, desktops, drawing tools | MobileShell, Desktops, DrawingSheet | Frame |
| New paper order, order confirm, trade ticket; the chart's order ticket and live ticket | OrderTicket, ChartTrade, LiveEntry | Frame: nothing in what they do |
| Screener's export; Hide choppy | ScreenerPanel, Smoothness | Look only: changed on another branch now, to take `popMenu` and `MenuItem` when merged |
