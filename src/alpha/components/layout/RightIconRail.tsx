import React from 'react'
import { useWorkspaceStore, type RightPanelTab } from '../../stores/useWorkspaceStore'
import { useAiAgentStore } from '../../stores/useAiAgentStore'
import { THEME_TOKENS } from '../../theme/tokens'

interface RailItem {
  id: RightPanelTab
  title: string
  icon: React.ReactNode
}

const RAIL_ITEMS: RailItem[] = [
  {
    id: 'watchlist',
    title: 'Watchlist, details and news (Alt+W)',
    icon: (
      <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
        <line x1="8" y1="6" x2="21" y2="6" />
        <line x1="8" y1="12" x2="21" y2="12" />
        <line x1="8" y1="18" x2="21" y2="18" />
        <line x1="3" y1="6" x2="3.01" y2="6" />
        <line x1="3" y1="12" x2="3.01" y2="12" />
        <line x1="3" y1="18" x2="3.01" y2="18" />
      </svg>
    )
  },
  {
    id: 'intelligence',
    title: 'AI Market Intelligence (Data Window)',
    icon: (
      <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
        <rect x="3" y="3" width="18" height="18" rx="2" />
        <line x1="3" y1="9" x2="21" y2="9" />
        <line x1="9" y1="21" x2="9" y2="9" />
      </svg>
    )
  },
  {
    id: 'news',
    title: 'News Headlines & Wire',
    icon: (
      <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
        <path d="M4 22h16a2 2 0 0 0 2-2V4a2 2 0 0 0-2-2H8a2 2 0 0 0-2 2v16a2 2 0 0 1-2 2Zm0 0a2 2 0 0 1-2-2v-9c0-1.1.9-2 2-2h2" />
        <path d="M18 14h-8" />
        <path d="M15 18h-5" />
        <path d="M10 6h8v4h-8V6Z" />
      </svg>
    )
  },
  {
    id: 'alerts',
    title: 'Alerts Manager (Alt+A)',
    icon: (
      <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
        <circle cx="12" cy="13" r="8" />
        <polyline points="12 9 12 13 15 15" />
        <path d="M5 3L2 6" />
        <path d="M22 6L19 3" />
      </svg>
    )
  }
]

export const RightIconRail: React.FC = () => {
  const { activeTab, isRightPanelOpen, setActiveTab, setSettingsModalOpen } = useWorkspaceStore()
  const isAiBusy = useAiAgentStore((state) => state.isBusy)

  const handleTabClick = (tabId: RightPanelTab): void => {
    setActiveTab(tabId)
  }

  return (
    <div
      style={{
        width: THEME_TOKENS.dimensions.rightRailWidth,
        height: '100%',
        backgroundColor: THEME_TOKENS.colors.bgSurface,
        borderLeft: `1px solid ${THEME_TOKENS.colors.borderSubtle}`,
        display: 'flex',
        flexDirection: 'column',
        alignItems: 'center',
        padding: '4px 0',
        gap: 2,
        overflowY: 'auto',
        scrollbarWidth: 'none',
        zIndex: 15,
        userSelect: 'none'
      }}
    >
      {RAIL_ITEMS.map((item) => {
        const isSelected = activeTab === item.id && isRightPanelOpen

        return (
          <button
            key={item.id}
            type="button"
            onClick={() => handleTabClick(item.id)}
            className={`tv-btn ${isSelected ? 'active' : ''}`}
            title={item.title}
            style={{
              position: 'relative',
              width: 32,
              height: 30,
              padding: 0,
              color: isSelected ? THEME_TOKENS.colors.accent : THEME_TOKENS.colors.textSecondary,
              backgroundColor: isSelected ? 'rgba(59, 130, 246, 0.15)' : 'transparent',
              borderRadius: 5,
              border: isSelected ? '1px solid rgba(59, 130, 246, 0.3)' : '1px solid transparent',
              boxShadow: isSelected ? 'inset 0 1px 0 rgba(255, 255, 255, 0.08), 0 0 10px rgba(59, 130, 246, 0.15)' : 'none'
            }}
          >
            {item.icon}
            {item.id === 'intelligence' && isAiBusy && (
              <span aria-label="AI agent running" style={{ position: 'absolute', width: 6, height: 6, borderRadius: '50%', background: THEME_TOKENS.colors.gold, boxShadow: '0 0 7px var(--gold)', right: 3, top: 3 }} />
            )}
          </button>
        )
      })}

      <div style={{ flex: 1 }} />

      <div style={{ width: 20, height: 1, backgroundColor: THEME_TOKENS.colors.borderSubtle, margin: '4px 0' }} />

      {/* Settings Modal Trigger */}
      <button
        type="button"
        onClick={() => setSettingsModalOpen(true)}
        className="tv-btn"
        title="Settings & API Credentials"
        style={{
          width: 32,
          height: 30,
          padding: 0,
          color: THEME_TOKENS.colors.textSecondary,
          borderRadius: 4
        }}
      >
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
          <circle cx="12" cy="12" r="3" />
          <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1 0 2.83 2 2 0 0 1-2.83 0l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-2 2 2 2 0 0 1-2-2v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83 0 2 2 0 0 1 0-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1-2-2 2 2 0 0 1 2-2h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 0-2.83 2 2 0 0 1 2.83 0l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 2-2 2 2 0 0 1 2 2v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 0 2 2 0 0 1 0 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 2 2 2 2 0 0 1-2 2h-.09a1.65 1.65 0 0 0-1.51 1z" />
        </svg>
      </button>
    </div>
  )
}
