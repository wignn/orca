/**
 * PIA Terminal - Workspace & Panel State (Zustand)
 * Manages right dock panel tab selection, collapse state, and modal dialogues.
 */

import { create } from 'zustand'

export type RightPanelTab =
  | 'watchlist'
  | 'intelligence'
  | 'news'
  | 'alerts'
  | 'settings'
export type AppTheme = 'dark' | 'light'

const getInitialTheme = (): AppTheme => {
  try {
    const saved = typeof localStorage !== 'undefined' ? localStorage.getItem('pia-theme') : null
    if (saved === 'light' || saved === 'dark') {
      if (typeof document !== 'undefined' && document.documentElement) {
        document.documentElement.setAttribute('data-theme', saved)
      }
      return saved
    }
  } catch {
    // fallback
  }
  if (typeof document !== 'undefined' && document.documentElement) {
    document.documentElement.setAttribute('data-theme', 'dark')
  }
  return 'dark'
}

const initialTheme = getInitialTheme()

interface WorkspaceState {
  theme: AppTheme
  activeTab: RightPanelTab
  isRightPanelOpen: boolean
  isSymbolSearchOpen: boolean
  isIndicatorModalOpen: boolean
  isSettingsModalOpen: boolean
  isSnapshotModalOpen: boolean
  snapshotDataUrl: string | null
  isImportPositionsModalOpen: boolean
  importPositionsModalTab?: 'quick' | 'import' | 'export'

  // Actions
  setTheme: (theme: AppTheme) => void
  toggleTheme: () => void
  setActiveTab: (tab: RightPanelTab) => void
  toggleRightPanel: () => void
  setSymbolSearchOpen: (open: boolean) => void
  setIndicatorModalOpen: (open: boolean) => void
  setSettingsModalOpen: (open: boolean) => void
  setImportPositionsModalOpen: (open: boolean, tab?: 'quick' | 'import' | 'export') => void
  openSnapshotModal: (url: string) => void
  closeSnapshotModal: () => void
}

export const useWorkspaceStore = create<WorkspaceState>((set) => ({
  theme: initialTheme,
  activeTab: 'watchlist',
  isRightPanelOpen: true,
  isSymbolSearchOpen: false,
  isIndicatorModalOpen: false,
  isSettingsModalOpen: false,
  isSnapshotModalOpen: false,
  snapshotDataUrl: null,
  isImportPositionsModalOpen: false,
  importPositionsModalTab: 'quick',

  setTheme: (theme: AppTheme) => {
    try {
      localStorage.setItem('pia-theme', theme)
    } catch {
      // ignore
    }
    if (typeof document !== 'undefined' && document.documentElement) {
      document.documentElement.setAttribute('data-theme', theme)
    }
    set({ theme })
  },

  toggleTheme: () =>
    set((state) => {
      const nextTheme: AppTheme = state.theme === 'dark' ? 'light' : 'dark'
      try {
        localStorage.setItem('pia-theme', nextTheme)
      } catch {
        // ignore
      }
      if (typeof document !== 'undefined' && document.documentElement) {
        document.documentElement.setAttribute('data-theme', nextTheme)
      }
      return { theme: nextTheme }
    }),

  setActiveTab: (tab: RightPanelTab) =>
    set((state) => {
      // If clicking the currently active tab, toggle panel open/closed
      if (state.activeTab === tab) {
        return { isRightPanelOpen: !state.isRightPanelOpen }
      }
      return { activeTab: tab, isRightPanelOpen: true }
    }),

  toggleRightPanel: () => set((state) => ({ isRightPanelOpen: !state.isRightPanelOpen })),
  setSymbolSearchOpen: (open: boolean) => set({ isSymbolSearchOpen: open }),
  setIndicatorModalOpen: (open: boolean) => set({ isIndicatorModalOpen: open }),
  setSettingsModalOpen: (open: boolean) => set({ isSettingsModalOpen: open }),
  setImportPositionsModalOpen: (open: boolean, tab?: 'quick' | 'import' | 'export') =>
    set((state) => ({
      isImportPositionsModalOpen: open,
      importPositionsModalTab: tab ?? (open ? state.importPositionsModalTab ?? 'quick' : state.importPositionsModalTab)
    })),
  openSnapshotModal: (url: string) => set({ isSnapshotModalOpen: true, snapshotDataUrl: url }),
  closeSnapshotModal: () => set({ isSnapshotModalOpen: false, snapshotDataUrl: null })
}))
