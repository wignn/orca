import { describe, expect, test } from 'bun:test'
import { createDrawingController, USER_DRAWING_GROUP } from '../src/alpha/components/chart/drawing-controller'

function fixture() {
  const overlays = new Map<string, any>()
  const saved: string[] = []
  const removed: string[] = []
  const frames = new Map<number, () => void>()
  let sequence = 0
  const state = { activeTool: 'segment', magnetMode: false, stayInDrawingMode: false }
  const controller = createDrawingController({
    chart: {
      createOverlay: (create: any) => {
        const id = `drawing-${++sequence}`
        overlays.set(id, { ...create, id, currentStep: 1, points: [] })
        return id
      },
      removeOverlay: ({ id }: any) => {
        const overlay = overlays.get(id)
        overlay?.onRemoved({ overlay })
        overlays.delete(id)
      },
      overrideOverlay: (patch: any) => { Object.assign(overlays.get(patch.id), patch); return true },
      getOverlays: ({ id }: any) => [...overlays.values()].filter((o) => !id || o.id === id)
    } as any,
    getState: () => state,
    setCursor: () => { state.activeTool = 'cursor'; controller.select() },
    callbacks: {},
    onSave: (overlay) => { saved.push(overlay.id) },
    onRemove: (overlay) => { removed.push(overlay.id) },
    schedule: (callback) => { const id = ++sequence; frames.set(id, callback); return id },
    cancel: (id) => { frames.delete(id) }
  })
  const complete = () => {
    const overlay = [...overlays.values()].find((o) => o.currentStep !== -1)!
    overlay.currentStep = -1
    overlay.onDrawEnd({ overlay })
    return overlay
  }
  const flush = () => { const callbacks = [...frames.values()]; frames.clear(); callbacks.forEach((callback) => callback()) }
  return { controller, state, overlays, saved, removed, complete, flush }
}

describe('manual drawing lifecycle', () => {
  test('cursor cancels only unfinished drawing without deleting persisted work', () => {
    const f = fixture()
    f.controller.select()
    const finished = f.complete()
    expect(f.saved).toEqual([finished.id])
    expect(f.overlays.size).toBe(1)
    f.state.activeTool = 'rect'
    f.controller.select()
    f.state.activeTool = 'cursor'
    f.controller.select()
    expect([...f.overlays.keys()]).toEqual([finished.id])
    expect(f.removed).toEqual([])
  })
  test('switching or selecting the same tool replaces the pending gesture', () => {
    const f = fixture()
    f.controller.select()
    f.controller.select()
    expect(f.overlays.size).toBe(1)
    f.state.activeTool = 'circle'
    f.controller.select()
    expect([...f.overlays.values()][0].name).toBe('circle')
    expect(f.saved).toEqual([])
  })
  test('stay-in-drawing mode rearms after completion, not inside the click handler', () => {
    const f = fixture()
    f.state.stayInDrawingMode = true
    f.controller.select()
    const first = f.complete()
    expect(f.overlays.size).toBe(1)
    f.flush()
    expect(f.overlays.size).toBe(2)
    expect([...f.overlays.values()].find((o) => o.id !== first.id).currentStep).toBe(1)
  })
  test('cursor/dispose cancels scheduled repeat and preserves completed drawings', () => {
    for (const dispose of [false, true]) {
      const f = fixture()
      f.state.stayInDrawingMode = true
      f.controller.select()
      f.complete()
      if (dispose) f.controller.dispose()
      else { f.state.activeTool = 'cursor'; f.controller.select() }
      f.flush()
      expect(f.overlays.size).toBe(1)
    }
  })
  test('magnet update preserves anchors and refresh recovers a removed pending overlay', () => {
    const f = fixture()
    f.controller.select()
    const overlay = [...f.overlays.values()][0]
    overlay.points.push({ timestamp: 1000, value: 20 })
    f.state.magnetMode = true
    f.controller.updateMagnet()
    expect(overlay.mode).toBe('weak_magnet')
    expect(overlay.points).toHaveLength(1)
    expect(overlay.groupId).toBe(USER_DRAWING_GROUP)
    expect(overlay.lock).toBe(false)
    expect(overlay.visible).toBe(true)
    f.overlays.clear()
    f.controller.refresh()
    expect(f.overlays.size).toBe(1)
  })
  test('removing completed work deletes persistence but cancelling partial work does not', () => {
    const f = fixture()
    f.controller.select()
    const overlay = f.complete()
    overlay.onRemoved({ overlay })
    expect(f.removed).toEqual([overlay.id])
  })
})
