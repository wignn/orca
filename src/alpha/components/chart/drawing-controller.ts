import type { Chart, Overlay, OverlayCreate } from 'klinecharts'

export const USER_DRAWING_GROUP = 'user-drawings'

/** Own only the unfinished manual drawing; cursor changes must not remove completed work. */
export function createDrawingController(options: {
  chart: Pick<Chart, 'createOverlay' | 'removeOverlay' | 'overrideOverlay' | 'getOverlays'>
  getState: () => { activeTool: string; magnetMode: boolean; stayInDrawingMode: boolean }
  setCursor: () => void
  callbacks: Pick<OverlayCreate, 'onPressedMoveEnd' | 'onSelected' | 'onDeselected'>
  onSave: (overlay: Overlay) => void
  onRemove: (overlay: Overlay) => void
  schedule: (callback: () => void) => number
  cancel: (id: number) => void
}) {
  let pendingId: string | null = null
  let frame: number | null = null
  let disposed = false
  const cancelPending = () => {
    if (frame !== null) options.cancel(frame)
    frame = null
    const id = pendingId
    pendingId = null
    if (id) options.chart.removeOverlay({ id })
  }
  const select = () => {
    cancelPending()
    if (disposed) return
    const state = options.getState()
    if (state.activeTool === 'cursor') return
    const tool = state.activeTool
    const id = options.chart.createOverlay({
      ...options.callbacks,
      name: tool,
      groupId: USER_DRAWING_GROUP,
      mode: state.magnetMode ? 'weak_magnet' : 'normal',
      // Global hide/lock applies to completed drawings, not the next drawing gesture.
      lock: false,
      visible: true,
      extendData: tool === 'simpleAnnotation' ? 'Text' : tool === 'simpleTag' ? 'Price' : undefined,
      onDrawEnd: ({ overlay }) => {
        pendingId = null
        options.onSave(overlay)
        if (!options.getState().stayInDrawingMode) {
          options.setCursor()
        } else {
          // Defer until KLineCharts finishes handling this click/release.
          frame = options.schedule(() => {
            frame = null
            if (!disposed && options.getState().activeTool === tool) select()
          })
        }
      },
      onRemoved: ({ overlay }) => {
        if (pendingId === overlay.id) pendingId = null
        if (overlay.currentStep === -1) options.onRemove(overlay)
      }
    })
    pendingId = typeof id === 'string' ? id : null
    if (!pendingId) options.setCursor()
  }
  return {
    select,
    updateMagnet: () => {
      if (pendingId) options.chart.overrideOverlay({ id: pendingId, mode: options.getState().magnetMode ? 'weak_magnet' : 'normal' })
    },
    refresh: () => {
      // A data reload can remove overlays without a store tool change.
      if (!pendingId || !options.chart.getOverlays({ id: pendingId }).length) select()
    },
    dispose: () => { disposed = true; cancelPending() }
  }
}
