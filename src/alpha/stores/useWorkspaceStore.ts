/**
 * PIA Terminal - Workspace & Panel State (Zustand)
 * Manages right dock panel tab selection, collapse state, and modal dialogues.
 */

import { create } from 'zustand'
import {
  getThemeSnapshot,
  setThemePreference,
  subscribeTheme,
  toggleTheme as toggleGlobalTheme,
} from '../../lib/theme'

export type RightPanelTab =
  | 'watchlist'
  | 'intelligence'
  | 'news'
  | 'alerts'
  | 'settings'
export type AppTheme = 'dark' | 'light'

const initialTheme: AppTheme = getThemeSnapshot().resolved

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
    const snapshot = setThemePreference(theme)
    set({ theme: snapshot.resolved })
  },

  toggleTheme: () => {
    const snapshot = toggleGlobalTheme()
    set({ theme: snapshot.resolved })
  },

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

subscribeTheme(() => {
  const next = getThemeSnapshot().resolved
  if (useWorkspaceStore.getState().theme !== next) {
    useWorkspaceStore.setState({ theme: next })
  }
})
