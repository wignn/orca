import React, { useEffect } from 'react'
import { Monitor, Moon, Sun } from 'lucide-react'
import { useWorkspaceStore } from '../../stores/useWorkspaceStore'
import { useSettingsStore } from '../../stores/useSettingsStore'
import { useUpdaterStore } from '../../stores/useUpdaterStore'
import { THEME_TOKENS } from '../../theme/tokens'
import { setThemePreference, useTheme, type ThemePreference } from '../../../lib/theme'

const SettingsModalContent: React.FC = () => {
  const { setSettingsModalOpen } = useWorkspaceStore()
  const { credentials } = useSettingsStore()
  const theme = useTheme()

  const {
    status: updaterStatus,
    isChecking: isCheckingUpdate,
    checkForUpdates,
    installUpdate
  } = useUpdaterStore()

  return (
    <div
      style={{
        position: 'fixed',
        inset: 0,
        backgroundColor: THEME_TOKENS.colors.modalBackdrop,
        backdropFilter: 'blur(4px)',
        zIndex: 100,
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        padding: 16
      }}
      onClick={(): void => setSettingsModalOpen(false)}
    >
      <div
        onClick={(e): void => e.stopPropagation()}
        style={{
          width: 'min(500px, 94vw)',
          maxHeight: 'min(600px, 86vh)',
          backgroundColor: THEME_TOKENS.colors.bgSurface,
          border: `1px solid ${THEME_TOKENS.colors.borderMedium}`,
          borderRadius: 8,
          boxShadow: THEME_TOKENS.colors.modalShadow,
          display: 'flex',
          flexDirection: 'column',
          overflow: 'hidden'
        }}
      >
        {/* Header */}
        <div
          style={{
            padding: '14px 16px',
            borderBottom: `1px solid ${THEME_TOKENS.colors.borderSubtle}`,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between'
          }}
        >
          <span style={{ fontWeight: 700, fontSize: 14, color: THEME_TOKENS.colors.textBright }}>
            Terminal Settings & System
          </span>
          <button
            type="button"
            onClick={(): void => setSettingsModalOpen(false)}
            className="tv-btn"
            style={{ padding: '2px 6px', fontSize: 11, color: THEME_TOKENS.colors.textSecondary }}
          >
            ESC
          </button>
        </div>

        {/* Content */}
        <div style={{ padding: '16px', display: 'flex', flexDirection: 'column', gap: 14 }}>
          {/* Appearance / Theme Card */}
          <div
            style={{
              padding: '12px 14px',
              borderRadius: 6,
              backgroundColor: THEME_TOKENS.colors.bgApp,
              border: `1px solid ${THEME_TOKENS.colors.borderSubtle}`,
              display: 'flex',
              flexDirection: 'column',
              gap: 10
            }}
          >
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
              <div>
                <div style={{ fontSize: 12, fontWeight: 600, color: THEME_TOKENS.colors.textPrimary }}>
                  Appearance & Color Theme
                </div>
                <div style={{ fontSize: 11, color: THEME_TOKENS.colors.textSecondary }}>
                  {theme.preference === 'system'
                    ? `Following system (${theme.systemTheme === 'light' ? 'Light' : 'Dark'})`
                    : theme.resolved === 'light'
                      ? 'Warm Alabaster Ivory'
                      : 'Obsidian Dark'}
                </div>
              </div>
              <div style={{ display: 'flex', gap: 4 }}>
                {(
                  [
                    { id: 'dark', label: 'Dark', icon: <Moon size={12} /> },
                    { id: 'light', label: 'Light', icon: <Sun size={12} /> },
                    { id: 'system', label: 'System', icon: <Monitor size={12} /> }
                  ] as Array<{ id: ThemePreference; label: string; icon: React.ReactNode }>
                ).map((option) => {
                  const active = theme.preference === option.id
                  return (
                    <button
                      key={option.id}
                      type="button"
                      className={`tv-btn ${active ? 'active' : ''}`}
                      aria-pressed={active}
                      onClick={(): void => {
                        setThemePreference(option.id)
                      }}
                      style={{
                        height: 26,
                        padding: '0 9px',
                        fontSize: 11,
                        border: `1px solid ${active ? THEME_TOKENS.colors.accent : THEME_TOKENS.colors.borderMedium}`
                      }}
                    >
                      {option.icon}
                      <span>{option.label}</span>
                    </button>
                  )
                })}
              </div>
            </div>
          </div>

          {/* Engine Status Card */}
          <div
            style={{
              padding: '12px 14px',
              borderRadius: 6,
              backgroundColor: THEME_TOKENS.colors.bgApp,
              border: `1px solid ${THEME_TOKENS.colors.borderSubtle}`,
              display: 'flex',
              flexDirection: 'column',
              gap: 8
            }}
          >
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
              <span style={{ fontSize: 12, fontWeight: 600, color: THEME_TOKENS.colors.textPrimary }}>
                Core Engine Network:
              </span>
              <span
                style={{
                  fontSize: 11,
                  fontWeight: 700,
                  padding: '2px 8px',
                  borderRadius: 3,
                  backgroundColor: 'rgba(8, 153, 129, 0.15)',
                  color: THEME_TOKENS.colors.bullish
                }}
              >
                ● Active (Managed)
              </span>
            </div>

            <div
              style={{
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                fontSize: 11,
                color: THEME_TOKENS.colors.textSecondary
              }}
            >
              <span>Security Runtime:</span>
              <span style={{ color: THEME_TOKENS.colors.textPrimary, fontSize: 11 }}>
                {credentials?.isSecureStorage ? 'Hardware-Encrypted SafeStorage' : 'Memory Runtime'}
              </span>
            </div>
          </div>

          {/* Software Updates Card */}
          <div
            style={{
              padding: '12px 14px',
              borderRadius: 6,
              backgroundColor: THEME_TOKENS.colors.bgApp,
              border: `1px solid ${THEME_TOKENS.colors.borderSubtle}`,
              display: 'flex',
              flexDirection: 'column',
              gap: 8
            }}
          >
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
              <span style={{ fontSize: 12, fontWeight: 600, color: THEME_TOKENS.colors.textPrimary }}>
                Software Updates:
              </span>
              <span
                style={{
                  fontFamily: THEME_TOKENS.typography?.fontMono || 'monospace',
                  fontSize: 11,
                  color: THEME_TOKENS.colors.textSecondary
                }}
              >
                Version: v{updaterStatus.currentVersion}
              </span>
            </div>

            <div
              style={{
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                fontSize: 11,
                color: THEME_TOKENS.colors.textSecondary
              }}
            >
              <div style={{ maxWidth: '65%' }}>
                <span>
                  {updaterStatus.state === 'idle' && 'Automatic background updates enabled'}
                  {updaterStatus.state === 'checking' && 'Checking for updates...'}
                  {updaterStatus.state === 'available' &&
                    `New release v${updaterStatus.availableVersion || ''} found. Starting download...`}
                  {updaterStatus.state === 'downloading' &&
                    `Downloading update (${updaterStatus.progressPercent ?? 0}%)...`}
                  {updaterStatus.state === 'downloaded' &&
                    `v${updaterStatus.availableVersion || ''} ready to apply.`}
                  {updaterStatus.state === 'not-available' && 'Application is up to date.'}
                  {updaterStatus.state === 'error' && (updaterStatus.error || 'Check failed')}
                </span>
                {updaterStatus.state === 'downloading' && (
                  <div
                    style={{
                      marginTop: 6,
                      width: '100%',
                      height: 4,
                      backgroundColor: 'rgba(255, 255, 255, 0.1)',
                      borderRadius: 2,
                      overflow: 'hidden'
                    }}
                  >
                    <div
                      style={{
                        width: `${updaterStatus.progressPercent ?? 0}%`,
                        height: '100%',
                        background: 'linear-gradient(90deg, #2962ff, #00bcd4)',
                        transition: 'width 0.25s ease'
                      }}
                    />
                  </div>
                )}
              </div>

              <div style={{ display: 'flex', gap: 6, alignItems: 'center' }}>
                {updaterStatus.state === 'downloaded' ? (
                  <button
                    type="button"
                    onClick={(): void => {
                      installUpdate()
                    }}
                    className="tv-btn active"
                    style={{
                      backgroundColor: THEME_TOKENS.colors.bullish,
                      color: '#ffffff',
                      fontSize: 11,
                      padding: '4px 10px',
                      borderRadius: 4,
                      fontWeight: 600
                    }}
                  >
                    Restart & Install
                  </button>
                ) : (
                  <button
                    type="button"
                    onClick={(): void => {
                      checkForUpdates()
                    }}
                    disabled={isCheckingUpdate || updaterStatus.state === 'downloading'}
                    className="tv-btn"
                    style={{
                      fontSize: 11,
                      padding: '4px 10px',
                      border: `1px solid ${THEME_TOKENS.colors.borderMedium}`
                    }}
                  >
                    {isCheckingUpdate ? 'Checking...' : 'Check for Updates'}
                  </button>
                )}
              </div>
            </div>
          </div>

          {/* Action buttons */}
          <div
            style={{
              display: 'flex',
              justifyContent: 'flex-end',
              alignItems: 'center',
              marginTop: 4
            }}
          >
            <button
              type="button"
              onClick={(): void => setSettingsModalOpen(false)}
              className="tv-btn active"
              style={{
                fontSize: 12,
                padding: '6px 16px',
                backgroundColor: THEME_TOKENS.colors.accent,
                color: THEME_TOKENS.colors.onAccent,
                borderRadius: 4,
                fontWeight: 600
              }}
            >
              Close
            </button>
          </div>
        </div>
      </div>
    </div>
  )
}

export const SettingsModal: React.FC = () => {
  const { isSettingsModalOpen } = useWorkspaceStore()
  if (!isSettingsModalOpen) return null
  return <SettingsModalContent />
}
