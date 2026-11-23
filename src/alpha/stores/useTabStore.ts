/**
 * PIA Terminal - Tab Management Store (Zustand)
 * Manages TradingView Desktop-style tabs at the top of the terminal.
 */

import { create } from 'zustand'
import { TIMEFRAMES } from '@shared/types'
import type { TerminalTabItem, Timeframe, ChartLayoutData } from '@shared/types'
import { useMarketStore } from './useMarketStore'
import { useChartStore } from './useChartStore'
import { useWorkspaceStore, type RightPanelTab } from './useWorkspaceStore'

const isDockPanel = (panel: string): panel is RightPanelTab =>
  panel === 'watchlist' || panel === 'intelligence' || panel === 'news' || panel === 'alerts'

interface TabState {
  tabs: TerminalTabItem[]
  activeTabId: string

  // Actions
  addTab: (custom?: Partial<TerminalTabItem>) => string
  closeTab: (tabId: string) => void
  setActiveTabId: (tabId: string) => void
  updateActiveTabSymbol: (symbol: string) => void
  updateActiveTabTimeframe: (timeframe: Timeframe) => void
  openLayoutInActiveTab: (layout: ChartLayoutData) => void
  openLayoutInNewTab: (layout: ChartLayoutData) => string
  openHubInNewTab: () => string
  switchToHub: () => void
  openControlPanelInNewTab: () => string
  switchToControlPanel: () => void
  openHeatmapInNewTab: () => string
  switchToHeatmap: () => void
}

const getInitialTabs = (): TerminalTabItem[] => {
  let symbol = 'XAUUSD'
  let timeframe: Timeframe = '15m'
  try {
    if (typeof localStorage !== 'undefined') {
      const savedSym = localStorage.getItem('pia_last_symbol')
      if (savedSym && savedSym.trim()) symbol = savedSym.trim().toUpperCase()
      const savedTf = localStorage.getItem('pia_last_timeframe')
      if (savedTf && TIMEFRAMES.includes(savedTf as Timeframe)) timeframe = savedTf as Timeframe
    }
  } catch {
    // ignore
  }

  return [
    {
      id: 'tab_initial_main',
      title: symbol || 'Live Chart',
      type: 'chart',
      layoutId: 'layout_live_main',
      symbol,
      timeframe,
      customName: symbol || 'Live Chart'
    }
  ]
}

export const useTabStore = create<TabState>((set, get) => ({
  tabs: getInitialTabs(),
  activeTabId: 'tab_initial_main',

  addTab: (custom = {}) => {
    const id = `tab_${Date.now()}_${Math.random().toString(36).slice(2, 7)}`
    const marketState = useMarketStore.getState()
    const newTab: TerminalTabItem = {
      id,
      title: custom.title || custom.symbol || 'New Tab',
      type: custom.type || 'chart',
      layoutId: custom.layoutId,
      symbol: custom.symbol || marketState.symbol || '',
      timeframe: custom.timeframe || marketState.timeframe || '1h',
      customName: custom.customName
    }

    set((state) => ({
      tabs: [...state.tabs, newTab],
      activeTabId: id
    }))

    // If opening a chart tab, synchronize market store
    if (newTab.type === 'chart') {
      useMarketStore.getState().setSymbolAndTimeframe(newTab.symbol, newTab.timeframe)
    }

    return id
  },

  closeTab: (tabId: string) => {
    const { tabs, activeTabId } = get()
    if (tabs.length <= 1) {
      // Keep a chart available when the last tab closes.
      const id = `tab_${Date.now()}`
      const market = useMarketStore.getState()
      set({
        tabs: [
          {
            id,
            title: market.symbol || 'Live Chart',
            type: 'chart',
            symbol: market.symbol || '',
            timeframe: market.timeframe
          }
        ],
        activeTabId: id
      })
      return
    }

    const targetIdx = tabs.findIndex((t) => t.id === tabId)
    const remainingTabs = tabs.filter((t) => t.id !== tabId)

    let nextActiveId = activeTabId
    if (activeTabId === tabId) {
      // Switch to adjacent tab
      const nextIdx = Math.max(0, targetIdx - 1)
      const nextTab = remainingTabs[nextIdx] || remainingTabs[0]
      nextActiveId = nextTab.id

      if (nextTab.type === 'chart') {
        useMarketStore.getState().setSymbolAndTimeframe(nextTab.symbol, nextTab.timeframe)
      }
    }

    set({
      tabs: remainingTabs,
      activeTabId: nextActiveId
    })
  },

  setActiveTabId: (tabId: string) => {
    const tab = get().tabs.find((t) => t.id === tabId)
    if (!tab) return

    set({ activeTabId: tabId })

    if (tab.type === 'chart') {
      useMarketStore.getState().setSymbolAndTimeframe(tab.symbol, tab.timeframe)
    }
  },

  updateActiveTabSymbol: (symbol: string) => {
    const { activeTabId, tabs } = get()
    set({
      tabs: tabs.map((t) =>
        t.id === activeTabId
          ? {
              ...t,
              symbol,
              title: t.customName ? t.customName : symbol
            }
          : t
      )
    })
  },

  updateActiveTabTimeframe: (timeframe: Timeframe) => {
    const { activeTabId, tabs } = get()
    set({
      tabs: tabs.map((t) => (t.id === activeTabId ? { ...t, timeframe } : t))
    })
  },

  openLayoutInActiveTab: (layout: ChartLayoutData) => {
    const { activeTabId, tabs } = get()

    // 1. Sync Market Store
    useMarketStore.getState().setSymbolAndTimeframe(layout.symbol, layout.timeframe)

    // 2. Sync Chart Store (chartType, indicators)
    const chartStore = useChartStore.getState()
    chartStore.setChartType(layout.chartType)

    // Apply indicators from layout
    if (layout.indicators && layout.indicators.length > 0) {
      // Reset active indicators to match layout
      useChartStore.setState({
        activeIndicators: layout.indicators.map((ind) => ({
          name: ind.name,
          shortName: ind.name,
          paneId: ind.paneId,
          visible: ind.visible
        }))
      })
    }

    // 3. Sync Workspace Store (activePanel)
    if (layout.activePanel) {
      if (isDockPanel(layout.activePanel)) useWorkspaceStore.getState().setActiveTab(layout.activePanel)
    }

    // 4. Update Tab metadata
    set({
      tabs: tabs.map((t) =>
        t.id === activeTabId
          ? {
              ...t,
              title: layout.name,
              type: 'chart',
              layoutId: layout.id,
              symbol: layout.symbol,
              timeframe: layout.timeframe,
              customName: layout.name
            }
          : t
      )
    })
  },

  openLayoutInNewTab: (layout: ChartLayoutData) => {
    const id = `tab_${Date.now()}_${Math.random().toString(36).slice(2, 7)}`
    const newTab: TerminalTabItem = {
      id,
      title: layout.name,
      type: 'chart',
      layoutId: layout.id,
      symbol: layout.symbol,
      timeframe: layout.timeframe,
      customName: layout.name
    }

    set((state) => ({
      tabs: [...state.tabs, newTab],
      activeTabId: id
    }))

    // Apply layout state
    useMarketStore.getState().setSymbolAndTimeframe(layout.symbol, layout.timeframe)
    useChartStore.getState().setChartType(layout.chartType)
    if (layout.indicators && layout.indicators.length > 0) {
      useChartStore.setState({
        activeIndicators: layout.indicators.map((ind) => ({
          name: ind.name,
          shortName: ind.name,
          paneId: ind.paneId,
          visible: ind.visible
        }))
      })
    }
    if (layout.activePanel) {
      if (isDockPanel(layout.activePanel)) useWorkspaceStore.getState().setActiveTab(layout.activePanel)
    }

    return id
  },

  openHubInNewTab: () => {
    const id = `tab_hub_${Date.now()}`
    const newTab: TerminalTabItem = {
      id,
      title: 'Supercharts Hub',
      type: 'hub',
      symbol: '',
      timeframe: '1h'
    }

    set((state) => ({
      tabs: [...state.tabs, newTab],
      activeTabId: id
    }))

    return id
  },

  switchToHub: () => {
    const { activeTabId, tabs } = get()
    set({
      tabs: tabs.map((t) =>
        t.id === activeTabId
          ? {
              ...t,
              type: 'hub',
              title: 'Supercharts Hub'
            }
          : t
      )
    })
  },

  openControlPanelInNewTab: () => {
    const id = `controlpanel_${Date.now()}`
    const newTab: TerminalTabItem = {
      id,
      title: 'Control Panel',
      type: 'controlpanel',
      symbol: 'XAUUSD',
      timeframe: '15m',
      customName: 'War Room'
    }

    set((state) => ({
      tabs: [...state.tabs, newTab],
      activeTabId: id
    }))
    return id
  },

  switchToControlPanel: () => {
    const { activeTabId, tabs } = get()
    set({
      tabs: tabs.map((t) =>
        t.id === activeTabId
          ? {
              ...t,
              type: 'controlpanel',
              title: 'Control Panel',
              customName: 'War Room'
            }
          : t
      )
    })
  },

  openHeatmapInNewTab: () => {
    const id = `heatmap_${Date.now()}`
    const newTab: TerminalTabItem = {
      id,
      title: 'Market Heatmap',
      type: 'heatmap',
      symbol: 'XAUUSD',
      timeframe: '15m',
      customName: 'Heatmap'
    }

    set((state) => ({
      tabs: [...state.tabs, newTab],
      activeTabId: id
    }))
    return id
  },

  switchToHeatmap: () => {
    const { activeTabId, tabs } = get()
    set({
      tabs: tabs.map((t) =>
        t.id === activeTabId
          ? {
              ...t,
              type: 'heatmap',
              title: 'Market Heatmap',
              customName: 'Heatmap'
            }
          : t
      )
    })
  }
}))

// Keep the active chart tab in sync with symbol/timeframe changes from the
// toolbar, watchlist, search, and global command bar.
useMarketStore.subscribe((state, previous) => {
  if (state.symbol === previous.symbol && state.timeframe === previous.timeframe) return
  const { activeTabId, tabs } = useTabStore.getState()
  const active = tabs.find((tab) => tab.id === activeTabId)
  if (active?.type !== 'chart') return
  useTabStore.setState({
    tabs: tabs.map((tab) => tab.id === activeTabId
      ? {
          ...tab,
          symbol: state.symbol || '',
          timeframe: state.timeframe,
          title: tab.customName ? tab.title : state.symbol || 'Live Chart'
        }
      : tab)
  })
})
